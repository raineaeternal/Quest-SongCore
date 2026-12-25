//! One level: reading, checking, hashing and timing its files.
//!
//! All it knows about the files comes from a [`BeatmapSource`].

use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail, ensure};
use beatmap_models::{v2, v4};
use log::warn;
use tokio::task::spawn_blocking;

use crate::audio;
use crate::beatmap::BeatmapSource;
use crate::cache::{Cache, CachedLevel, Stamp};
use crate::details::{CharacteristicDetails, LevelDetails};
use crate::hash;
use crate::info::{Info, is_v4};
use crate::library::hash_from_level_id;
use crate::scan::Found;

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
    /// Of what it was loaded from.
    pub stamps: Vec<Stamp>,
}

impl AsRef<Level> for Level {
    fn as_ref(&self) -> &Level {
        self
    }
}

impl Level {
    /// Loads the level at `found` from its `source`. If the game cannot read it there, it
    /// is unpacked into a folder of its own in `unpack_folder`. Also returns what to
    /// cache, or `None` if the cache has it.
    pub async fn load(
        source: &mut BeatmapSource,
        found: &Found,
        cache: &Cache,
        unpack_folder: &Path,
    ) -> Result<(Self, Option<CachedLevel>)> {
        // Read and parse the Info.dat.
        let (info_name, info_text) = source.read_info().await.context("cannot read info.dat")?;
        let info_text = String::from_utf8(info_text).context("info.dat is not UTF-8")?;
        let (info_text, parsed) = spawn_blocking(move || {
            let parsed = parse(&info_text);
            (info_text, parsed)
        })
        .await?;
        let (info, details) = parsed.context("invalid info.dat")?;
        ensure!(!info.difficulties.is_empty(), "no difficulties");

        // Take the stamps before reading the files, so that a change meanwhile is noticed.
        let mut names = info.files();
        names.insert(0, &info_name);
        let (stamps, missing) = source.check(&names).await?;
        if let Some(name) = missing {
            bail!("missing level file '{name}'");
        }

        // Hashing and timing read whole files, so only do it if the stamps are not cached.
        let cached = found.path.to_str().and_then(|path| cache.get(path, &stamps));
        let (known, new) = match cached {
            Some(cached) => (cached.clone(), None),
            None => {
                let hash = hash::hash(source, &info_text, &info.hashed_files())
                    .await
                    .context("cannot hash the level")?;
                let mut song = source.open(&info.song_file).await.context("cannot open the song")?;
                let length = spawn_blocking(move || audio::length(&mut *song)).await?;
                // NaN and infinity cannot be saved, and are of no use to the game.
                let length = length.filter(|length| length.is_finite()).unwrap_or_else(|| {
                    let path = found.path.display();
                    warn!("Cannot tell the length of the song in {path}, so it will be 0");
                    0.0
                });
                let new = CachedLevel { stamps, hash, length };
                (new.clone(), Some(new))
            }
        };

        // TODO: Replace `FileSystemBeatmapLevelData` and `FileSystemPreviewMediaData`
        // with C++ custom types implementing `IBeatmapLevelData` and
        // `IPreviewMediaData` that read from a `BeatmapSource`. Then zips need no
        // unpacking.
        let folder = source.unpack(unpack_folder).await.context("cannot unpack")?;
        let suffix = if found.wip { " WIP" } else { "" };
        let level = Level {
            path: found.path.clone(),
            folder,
            id: format!("custom_level_{}{suffix}", known.hash),
            wip: found.wip,
            duration: known.length,
            info,
            details,
            info_text,
            stamps: known.stamps,
        };
        Ok((level, new))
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
    Ok(if is_v4(info) {
        let info = v4::Info::from_json(info)?;
        let details = LevelDetails::from(&info);
        (info.into(), details)
    } else {
        let info = v2::Info::from_json(info)?;
        let details = LevelDetails::from(&info);
        (info.into(), details)
    })
}
