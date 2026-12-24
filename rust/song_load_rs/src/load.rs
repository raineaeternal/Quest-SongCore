//! Loading one level: reading, checking, hashing and timing its files. The game
//! parses the `Info.dat` and creates the level object, through [`Game`].
//!
//! This blocks. [`crate::loader`] runs it on threads for that.

use std::path::{Path, PathBuf};
use std::sync::{Arc, RwLock};

use anyhow::{Context, Result, bail};
use log::{error, warn};

use crate::beatmap::BeatmapSource;
use crate::cache::SongCache;
use crate::details::{self, LevelDetails, SaveDataVersion};
use crate::hash::DifficultyFiles;
use crate::level::{LevelFiles, set_length};
use crate::library::Level;

/// What only the game can do.
///
/// Every method is called on the thread that loads the level, one after the
/// other, so `SaveData` never moves between threads.
pub trait Game {
    /// A parsed `Info.dat`.
    type SaveData;
    /// A level the game can show.
    type Object;

    fn parse(&self, info: &LevelInfo) -> Result<Self::SaveData>;

    /// The files `data` names. They come from the game's parser, so that a level
    /// is hashed from the same files that the game opens.
    fn names(&self, data: &Self::SaveData) -> Result<FileNames>;

    /// The song's length in seconds, worked out from a difficulty. Only called
    /// if the audio file does not say.
    fn length_from_map(&self, data: &Self::SaveData, files: &LevelFiles) -> Result<f32>;

    fn create(&self, data: Self::SaveData, level: &CheckedLevel) -> Result<Self::Object>;
}

/// An `Info.dat`.
#[derive(Clone, Debug)]
pub struct LevelInfo {
    /// The whole text, for mods that read their own custom data.
    pub text: Arc<str>,
    pub version: SaveDataVersion,
    /// The requirements, colors and play flags in the custom data. `None` if
    /// it is malformed, which does not stop the level from loading.
    pub details: Option<LevelDetails>,
}

impl LevelInfo {
    pub fn read(source: &BeatmapSource) -> Result<Self> {
        let name = source.get_info_dat_name().context("no info.dat")?;
        Ok(Self::parse(&read_text(source, name)?))
    }

    fn parse(text: &str) -> Self {
        let version = if LevelFiles::is_v4(text) {
            SaveDataVersion::V4
        } else {
            SaveDataVersion::V3
        };
        let details = serde_json::from_str::<serde_json::Value>(text)
            .ok()
            .and_then(|doc| details::parse(&doc, version));
        LevelInfo {
            text: Arc::from(text),
            version,
            details,
        }
    }
}

/// The files an `Info.dat` names. An absent name is empty.
#[derive(Clone, Debug, Default)]
pub struct FileNames {
    pub song: String,
    pub cover: String,
    /// V4 only.
    pub audio_data: Option<String>,
    /// The beatmap and lightshow of each difficulty.
    pub difficulties: Vec<(String, String)>,
}

impl FileNames {
    fn files<'a>(&'a self, source: &'a BeatmapSource) -> LevelFiles<'a> {
        LevelFiles {
            source,
            song: Path::new(&self.song),
            cover: Path::new(&self.cover),
            audio_data: self.audio_data.as_deref().map(Path::new),
            difficulties: self
                .difficulties
                .iter()
                .map(|(beatmap, lightshow)| DifficultyFiles {
                    beatmap: Path::new(beatmap),
                    lightshow: Path::new(lightshow),
                })
                .collect(),
        }
    }
}

/// A level whose files all exist, ready for [`Game::create`].
pub struct CheckedLevel<'a> {
    pub id: &'a str,
    /// Has the level's files, for the game to open by path.
    pub folder: &'a Path,
    pub names: &'a FileNames,
    /// The song's length in seconds.
    pub duration: f32,
}

/// A level object, and the `Info.dat` it was made from.
#[derive(Clone, Debug)]
pub struct Loaded<T> {
    pub object: T,
    /// The text of the `Info.dat`.
    pub info: Arc<str>,
    pub version: SaveDataVersion,
    /// The custom data of the `Info.dat`, if it parsed.
    pub details: Option<LevelDetails>,
}

/// A whole text file of a level.
pub fn read_text(source: &BeatmapSource, name: &Path) -> Result<String> {
    source
        .get_file_text(name)
        .with_context(|| source.get_real_path().join(name).display().to_string())
}

/// Loads the level at `path`, a folder or a zip. A zip is unpacked into a folder
/// of its own in `unpack_folder`.
pub fn load<G: Game>(
    game: &G,
    cache: &RwLock<impl SongCache>,
    unpack_folder: &Path,
    path: &Path,
    wip: bool,
) -> Result<Level<Loaded<G::Object>>> {
    let source = BeatmapSource::from_path(path)?;
    // Read first, to not unpack a zip that is something else.
    let info = LevelInfo::read(&source)?;
    // TODO: Replace `FileSystemBeatmapLevelData` and `FileSystemPreviewMediaData`
    // with C++ custom types implementing `IBeatmapLevelData` and
    // `IPreviewMediaData` that read from a `BeatmapSource`. Then zips need no
    // unpacking.
    let folder = source.unpack(unpack_folder).context("cannot unpack")?;
    let data = game.parse(&info)?;
    create(game, cache, &source, folder, wip, info, data)
}

/// Creates the level from an `Info.dat` that is already parsed. `folder` has the
/// files of `source`, for the game to open by path.
pub fn create<G: Game>(
    game: &G,
    cache: &RwLock<impl SongCache>,
    source: &BeatmapSource,
    folder: PathBuf,
    wip: bool,
    info: LevelInfo,
    data: G::SaveData,
) -> Result<Level<Loaded<G::Object>>> {
    let names = game.names(&data)?;
    let files = names.files(source);
    let id = level_id(&files, cache, wip)?;
    let duration = song_length(&files, cache, || game.length_from_map(&data, &files));
    let level = CheckedLevel {
        id: &id,
        folder: &folder,
        names: &names,
        duration,
    };
    let object = game.create(data, &level)?;
    Ok(Level {
        id,
        folder,
        wip,
        object: Loaded {
            object,
            info: info.text,
            version: info.version,
            details: info.details,
        },
    })
}

/// The level hash, or `None` after logging why there is none.
pub fn level_hash(files: &LevelFiles, cache: &RwLock<impl SongCache>) -> Option<String> {
    let location = files.source.get_real_path();
    let missing = |name: &Path| {
        let file = location.join(name);
        error!("Cannot hash missing file {}", file.display());
    };
    let hash = files.hash(cache, missing)?;
    // A cached hash comes from a file on disk, so do not trust its length.
    if hash.len() != 40 {
        error!("Invalid cached hash for {}", location.display());
        return None;
    }
    Some(hash)
}

/// Checks the level's files and returns its ID.
fn level_id(files: &LevelFiles, cache: &RwLock<impl SongCache>, wip: bool) -> Result<String> {
    if let Some(file) = files.missing_file() {
        bail!("missing level file '{}'", file.display());
    }
    let hash = level_hash(files, cache).context("could not hash the level")?;
    let suffix = if wip { " WIP" } else { "" };
    Ok(format!("custom_level_{hash}{suffix}"))
}

/// The song's length, worked out from the map if the audio file does not say.
fn song_length(
    files: &LevelFiles,
    cache: &RwLock<impl SongCache>,
    from_map: impl FnOnce() -> Result<f32>,
) -> f32 {
    files.length(cache).unwrap_or_else(|| {
        let length = from_map().unwrap_or_else(|error| {
            warn!(
                "No length for {}, so it will be 0: {error:#}",
                files.source.get_real_path().display()
            );
            0.0
        });
        set_length(cache, files.source, length);
        length
    })
}
