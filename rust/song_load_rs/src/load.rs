//! Loading one level: reading, checking, hashing and timing its files.
//!
//! This blocks. [`crate::loader`] runs it on threads for that.

use std::path::{Path, PathBuf};
use std::sync::RwLock;

use anyhow::{Context, Result, bail, ensure};
use beatmap_models::{v2, v4};
use log::{error, warn};

use crate::beatmap::BeatmapSource;
use crate::cache::SongCache;
use crate::details::{CharacteristicDetails, LevelDetails};
use crate::info::Info;
use crate::level::LevelFiles;
use crate::library::hash_from_level_id;

/// What the files of a level say. All that its Info.dat names exist.
#[derive(Clone, Debug, PartialEq)]
pub struct Level {
    /// The folder or zip it was loaded from.
    pub path: PathBuf,
    /// Where the game reads its files. For a zip that is the unpacked copy.
    pub folder: PathBuf,
    pub id: String,
    pub wip: bool,
    /// The song's length in seconds, 0 if unknown.
    pub duration: f32,
    pub info: Info,
    /// The custom data in the Info.dat.
    pub details: LevelDetails,
    /// The whole Info.dat, for mods that read their own custom data.
    pub info_text: String,
}

impl AsRef<Level> for Level {
    fn as_ref(&self) -> &Level {
        self
    }
}

impl Level {
    /// Loads the level at `path`, a folder or a zip. A zip is unpacked into a
    /// folder of its own in `unpack_folder`.
    pub fn load(
        cache: &RwLock<impl SongCache>,
        unpack_folder: &Path,
        path: &Path,
        wip: bool,
    ) -> Result<Self> {
        let source = BeatmapSource::from_path(path)?;
        // Read first, to not unpack a zip that is something else.
        let name = source.get_info_dat_name().context("no info.dat")?;
        let info_text = source
            .get_file_text(name)
            .with_context(|| path.join(name).display().to_string())?;
        let (info, details) = parse(&info_text).context("invalid info.dat")?;
        ensure!(!info.difficulties.is_empty(), "no difficulties");

        // TODO: Replace `FileSystemBeatmapLevelData` and `FileSystemPreviewMediaData`
        // with C++ custom types implementing `IBeatmapLevelData` and
        // `IPreviewMediaData` that read from a `BeatmapSource`. Then zips need no
        // unpacking.
        let folder = source.unpack(unpack_folder).context("cannot unpack")?;
        let files = info.files(&source);
        let id = level_id(&files, cache, wip)?;
        let duration = song_length(&files, cache);
        drop(files);
        Ok(Level {
            path: path.to_owned(),
            folder,
            id,
            wip,
            duration,
            info,
            details,
            info_text,
        })
    }

    pub fn hash(&self) -> &str {
        hash_from_level_id(&self.id)
    }

    /// The custom data for a characteristic, by serialized name.
    pub fn characteristic_details(&self, name: &str) -> Option<&CharacteristicDetails> {
        self.details.characteristics.get(name)
    }

    /// The custom data for a characteristic and a `BeatmapDifficulty` value.
    pub fn difficulty_details(
        &self,
        characteristic: &str,
        difficulty: i32,
    ) -> Option<&v4::DifficultyCustomData> {
        let difficulties = &self.characteristic_details(characteristic)?.difficulties;
        let mut difficulties = difficulties.iter();
        let (_, details) = difficulties.find(|&(&name, _)| name as i32 == difficulty)?;
        Some(details)
    }
}

fn parse(info: &str) -> serde_json::Result<(Info, LevelDetails)> {
    Ok(if LevelFiles::is_v4(info) {
        let info = v4::Info::from_json(info)?;
        let details = LevelDetails::from(&info);
        (info.into(), details)
    } else {
        let info = v2::Info::from_json(info)?;
        let details = LevelDetails::from(&info);
        (info.into(), details)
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
