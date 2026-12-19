//! What level loading needs from a level's files: `BasicVerifyMap`, the hash
//! and `GetLengthForLevel`.
//!
//! Filenames come from the save data the game has already parsed, so Info.dat
//! is never parsed a second time.

use std::path::{Path, PathBuf};
use std::sync::RwLock;

use smallvec::SmallVec;

use crate::audio;
use crate::beatmap::BeatmapSource;
use crate::cache::{SongCache, get_metadata, update_metadata};
use crate::hash::{self, DifficultyFiles};

/// Most levels have one characteristic with at most five difficulties.
pub type DifficultyList<'a> = SmallVec<[DifficultyFiles<'a>; 5]>;

/// The files a level's Info.dat names, whatever its version.
pub struct LevelFiles<'a> {
    pub source: &'a BeatmapSource,
    pub song: &'a Path,
    pub cover: &'a Path,
    /// V4 only.
    pub audio_data: Option<&'a Path>,
    pub difficulties: DifficultyList<'a>,
}

impl LevelFiles<'_> {
    /// The first file Info.dat names that does not exist, under the level's
    /// location.
    pub fn missing_file(&self) -> Option<PathBuf> {
        let difficulties = self.difficulties.iter().flat_map(|difficulty| {
            let lightshow = Some(difficulty.lightshow).filter(|l| !l.as_os_str().is_empty());
            [Some(difficulty.beatmap), lightshow]
        });
        [Some(self.song), Some(self.cover), self.audio_data]
            .into_iter()
            .chain(difficulties)
            .flatten()
            .find(|name| !self.source.has_file(name))
            .map(|name| self.source.get_real_path().join(name))
    }

    /// The level hash, from the cache if the files are unchanged. `missing` gets
    /// the name of each file that does not exist.
    pub fn hash<C: SongCache + ?Sized>(
        &self,
        cache: &RwLock<C>,
        missing: impl FnMut(&Path),
    ) -> Option<String> {
        let entry = get_metadata(cache, self.source)?;
        if entry.hash.is_some() {
            return entry.hash;
        }
        let difficulties = self.difficulties.iter().copied();
        let sha1 = match self.audio_data {
            Some(audio) => hash::hash_v4(self.source, audio, difficulties, missing),
            None => hash::hash_v2(self.source, difficulties.map(|d| d.beatmap), missing),
        }?;
        update_metadata(cache, self.source, entry.fingerprint, |entry| {
            entry.hash = Some(sha1.clone());
        });
        Some(sha1)
    }

    /// The song's length in seconds, from the cache or the audio file. `None`
    /// means it has to come from the map; pass that to [`set_length`].
    pub fn length<C: SongCache + ?Sized>(&self, cache: &RwLock<C>) -> Option<f32> {
        let entry = get_metadata(cache, self.source);
        if let Some(duration) = entry.as_ref().and_then(|entry| entry.song_length) {
            return Some(duration);
        }
        let duration = audio::length(&mut *self.source.open_file(self.song).ok()?)?;
        if let Some(entry) = entry {
            update_metadata(cache, self.source, entry.fingerprint, |entry| {
                entry.song_length = Some(duration);
            });
        }
        Some(duration)
    }
}

/// Remembers a length worked out from the map.
pub fn set_length<C: SongCache + ?Sized>(cache: &RwLock<C>, level: &BeatmapSource, duration: f32) {
    if let Some(entry) = get_metadata(cache, level) {
        update_metadata(cache, level, entry.fingerprint, |entry| {
            entry.song_length = Some(duration);
        });
    }
}
