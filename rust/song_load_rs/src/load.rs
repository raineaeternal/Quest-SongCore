//! Loading one level: reading, checking, hashing and timing its files. The caller
//! makes the game's object from the [`LevelData`] this returns.
//!
//! This blocks. [`crate::loader`] runs it on threads for that.

use std::path::Path;
use std::sync::{Arc, RwLock};

use anyhow::{Context, Result, bail};
use log::{error, warn};
use serde_json::Value;

use crate::beatmap::BeatmapSource;
use crate::cache::SongCache;
use crate::details::{self, LevelDetails, SaveDataVersion};
use crate::hash::DifficultyFiles;
use crate::level::LevelFiles;
use crate::library::Level;

/// What a level's files say. All the files it names exist.
#[derive(Clone, Debug)]
pub struct LevelData {
    /// The whole text of the `Info.dat`, for the game's parser and for mods that
    /// read their own custom data.
    pub info: Arc<str>,
    pub version: SaveDataVersion,
    /// The requirements, colors and play flags in the custom data. `None` if
    /// it is malformed, which does not stop the level from loading.
    pub details: Option<LevelDetails>,
    pub files: FileNames,
    /// The song's length in seconds, 0 if unknown.
    pub duration: f32,
}

/// The files an `Info.dat` names. An absent name is empty.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FileNames {
    pub song: String,
    pub cover: String,
    /// V4 only.
    pub audio_data: Option<String>,
    /// The beatmap and lightshow of each difficulty.
    pub difficulties: Vec<(String, String)>,
}

/// A string member, or an empty string if there is none.
fn text(object: &Value, key: &str) -> String {
    object[key].as_str().unwrap_or_default().to_owned()
}

/// The objects in an array member. Like the game, this skips nulls.
fn objects<'a>(object: &'a Value, key: &str) -> impl Iterator<Item = &'a Value> {
    let items = object[key].as_array().map_or(&[][..], Vec::as_slice);
    items.iter().filter(|item| item.is_object())
}

impl FileNames {
    pub fn parse(info: &Value, version: SaveDataVersion) -> Self {
        match version {
            SaveDataVersion::V3 => FileNames {
                song: text(info, "_songFilename"),
                cover: text(info, "_coverImageFilename"),
                audio_data: None,
                difficulties: objects(info, "_difficultyBeatmapSets")
                    .flat_map(|set| objects(set, "_difficultyBeatmaps"))
                    .map(|map| (text(map, "_beatmapFilename"), String::new()))
                    .collect(),
            },
            SaveDataVersion::V4 => FileNames {
                song: text(&info["audio"], "songFilename"),
                cover: text(info, "coverImageFilename"),
                audio_data: Some(text(&info["audio"], "audioDataFilename")),
                difficulties: objects(info, "difficultyBeatmaps")
                    .map(|map| {
                        (
                            text(map, "beatmapDataFilename"),
                            text(map, "lightshowDataFilename"),
                        )
                    })
                    .collect(),
            },
        }
    }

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

/// Loads the level at `path`, a folder or a zip. A zip is unpacked into a folder
/// of its own in `unpack_folder`.
pub fn load(
    cache: &RwLock<impl SongCache>,
    unpack_folder: &Path,
    path: &Path,
    wip: bool,
) -> Result<Level<LevelData>> {
    let source = BeatmapSource::from_path(path)?;
    // Read first, to not unpack a zip that is something else.
    let name = source.get_info_dat_name().context("no info.dat")?;
    let info = source
        .get_file_text(name)
        .with_context(|| path.join(name).display().to_string())?;
    let version = if LevelFiles::is_v4(&info) {
        SaveDataVersion::V4
    } else {
        SaveDataVersion::V3
    };
    // Some editors write a byte order mark, which is not JSON.
    let json = info.trim_start_matches('\u{feff}');
    let json = serde_json::from_str(json).context("invalid info.dat")?;
    let names = FileNames::parse(&json, version);

    // TODO: Replace `FileSystemBeatmapLevelData` and `FileSystemPreviewMediaData`
    // with C++ custom types implementing `IBeatmapLevelData` and
    // `IPreviewMediaData` that read from a `BeatmapSource`. Then zips need no
    // unpacking.
    let folder = source.unpack(unpack_folder).context("cannot unpack")?;
    let files = names.files(&source);
    let id = level_id(&files, cache, wip)?;
    let duration = song_length(&files, cache);
    drop(files);
    Ok(Level {
        id,
        folder,
        wip,
        object: LevelData {
            details: details::parse(&json, version),
            info: info.into(),
            version,
            files: names,
            duration,
        },
    })
}

/// Checks the level's files and returns its ID.
fn level_id(files: &LevelFiles, cache: &RwLock<impl SongCache>, wip: bool) -> Result<String> {
    if let Some(file) = files.missing_file() {
        bail!("missing level file '{}'", file.display());
    }
    let missing = |name: &Path| {
        let file = files.source.get_real_path().join(name);
        error!("Cannot hash missing file {}", file.display());
    };
    let hash = files.hash(cache, missing).context("could not hash the level")?;
    // A cached hash comes from a file on disk, so do not trust its length.
    if hash.len() != 40 {
        bail!("invalid cached hash '{hash}'");
    }
    let suffix = if wip { " WIP" } else { "" };
    Ok(format!("custom_level_{hash}{suffix}"))
}

/// The song's length in seconds. 0 if the audio file does not say, which is not
/// remembered, so that a replaced file is read again.
fn song_length(files: &LevelFiles, cache: &RwLock<impl SongCache>) -> f32 {
    files.length(cache).unwrap_or_else(|| {
        let song = files.source.get_real_path().join(files.song);
        warn!("Cannot tell the length of {}, so it will be 0", song.display());
        0.0
    })
}
