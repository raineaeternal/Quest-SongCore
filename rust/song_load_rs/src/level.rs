//! One level: reading, checking, hashing and timing its files.
//!
//! All it knows about the files comes from a [`BeatmapSource`].

use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail, ensure};
use beatmap_models::{v2, v4};
use log::warn;

use crate::audio;
use crate::beatmap::{BeatmapSource, INFO_NAMES};
use crate::cache::{Cache, CachedLevel, Stamps};
use crate::details::{CharacteristicDetails, LevelDetails};
use crate::hash;
use crate::info::{Info, is_v4};
use crate::library::hash_from_level_id;
use crate::scan::FoundLevel;

/// What the files of a level say.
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
    /// Without what needs a file in [`Self::missing`], except the cover.
    pub info: Info,
    /// The files that the Info.dat names, but that do not exist.
    pub missing: Vec<String>,
    /// The custom data in the Info.dat.
    pub details: LevelDetails,
    /// The whole Info.dat, for mods that read their own custom data.
    pub info_text: String,
    /// Of what it was cached from. The files may have changed since, see [`Self::is_unchanged`].
    pub stamps: Stamps,
}

impl AsRef<Level> for Level {
    fn as_ref(&self) -> &Level {
        self
    }
}

impl Level {
    /// Loads the level at `found` from its `source`. If the game cannot read it there, it
    /// is unpacked into a folder of its own in `unpack_folder`. Also returns what to
    /// cache, or `None` if the cache has it. Blocks.
    ///
    /// With `check`, the cache only counts if the files are the same. Without, it always does, and
    /// only the Info.dat is read. Of a cached level, only files that were missing are looked up then.
    pub fn load(
        source: &mut BeatmapSource,
        found: &FoundLevel,
        cache: &Cache,
        unpack_folder: &Path,
        check: bool,
    ) -> Result<(Self, Option<CachedLevel>)> {
        let path = found.path.to_str();
        let unchecked = path.filter(|_| !check).and_then(|path| cache.get_unchecked(path));

        // Read and parse the Info.dat. Take the stamps before reading the files, so that a change
        // meanwhile is noticed.
        if unchecked.is_none() {
            source.stamp_info();
        }
        let (info_name, info_text) = source.read_info().context("cannot read info.dat")?;
        let info_text = String::from_utf8(info_text).context("info.dat is not UTF-8")?;
        let (mut info, details) = parse(&info_text).context("invalid info.dat")?;

        // Find out which files exist.
        let mut names = info.files();
        let (stamps, missing) = if let Some(cached) = unchecked {
            // Those with a stamp did, so only look up the others.
            if let Stamps::Files(files) = &cached.stamps {
                names.retain(|&name| !files.contains_key(name));
            }
            let (_, missing) = source.check(&names)?;
            (cached.stamps.clone(), missing)
        } else {
            names.insert(0, &info_name);
            source.check(&names)?
        };
        // As in PC SongCore, a level needs no other file.
        for name in [&*info_name, &*info.song_file] {
            if name.is_empty() || missing.contains(&name) {
                bail!("missing level file '{name}'");
            }
        }

        // Hashing and timing read whole files, so only do it if the stamps are not cached.
        let cached = unchecked.or_else(|| path.and_then(|path| cache.get(path, &stamps)));
        let (known, new) = if let Some(cached) = cached {
            (cached.clone(), None)
        } else {
            // PC SongCore skips the missing ones too.
            let mut hashed = info.hashed_files();
            hashed.retain(|name| !name.is_empty() && !missing.contains(name));
            let hash =
                hash::hash(source, &info_text, &hashed).context("cannot hash the level")?;
            let mut song = source.open(&info.song_file).context("cannot open the song")?;
            let length = audio::length(&mut *song);
            // NaN and infinity cannot be saved, and are of no use to the game.
            let length = length.filter(|length| length.is_finite()).unwrap_or_else(|| {
                let path = found.path.display();
                warn!("Cannot tell the length of the song in {path}, so it will be 0");
                0.0
            });
            let new = CachedLevel { stamps, hash, length };
            (new.clone(), Some(new))
        };

        let missing: Vec<String> = missing.into_iter().map(str::to_owned).collect();
        let all = info.difficulties.len();
        info.remove_missing(&missing);
        let left_out = all - info.difficulties.len();
        if !missing.is_empty() || left_out > 0 {
            warn!(
                "Missing files in {}: {missing:?}. Left out {left_out} of {all} difficulties",
                found.path.display(),
            );
        }
        ensure!(!info.difficulties.is_empty(), "no difficulties");

        // TODO: Replace `FileSystemBeatmapLevelData` and `FileSystemPreviewMediaData`
        // with C++ custom types implementing `IBeatmapLevelData` and
        // `IPreviewMediaData` that read from a `BeatmapSource`. Then zips need no
        // unpacking.
        let folder = source.unpack(unpack_folder).context("cannot unpack")?;
        let suffix = if found.wip { " WIP" } else { "" };
        let level = Level {
            path: found.path.clone(),
            folder,
            id: format!("custom_level_{}{suffix}", known.hash),
            wip: found.wip,
            duration: known.length,
            info,
            missing,
            details,
            info_text,
            stamps: known.stamps,
        };
        Ok((level, new))
    }

    /// Whether its files are still those that it was hashed from. Reads none of them. Blocks.
    pub fn is_unchanged(&self) -> bool {
        // Which Info.dat it was loaded with. A zip has none.
        let mut info = None;
        if let Stamps::Files(files) = &self.stamps {
            for name in INFO_NAMES {
                if files.contains_key(name) {
                    info = Some(name.to_owned());
                    break;
                }
            }
        }
        let found = FoundLevel { path: self.path.clone(), wip: self.wip, info };
        self.is_unchanged_in(&mut BeatmapSource::new(&found))
    }

    /// As [`Self::is_unchanged`], with a source that may have the stamps already.
    pub(crate) fn is_unchanged_in(&self, source: &mut BeatmapSource) -> bool {
        let mut names = self.info.files();
        names.extend(self.missing.iter().map(String::as_str));
        source.is_unchanged(&names, &self.stamps)
    }

    /// The SHA-1 of its files, as in the ID.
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

/// Reads an Info.dat of any version.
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
