//! Hashes and lengths kept between launches, keyed by the beatmap's path.

mod file_cache;
mod mem_cache;

use std::io;
use std::path::{Path, PathBuf};

pub use file_cache::FileCache;
pub use mem_cache::MemCache;

use crate::beatmap::BeatmapSource;

/// What is remembered about a beatmap.
#[derive(Clone, Debug, PartialEq)]
pub struct BeatmapMetadata {
    pub path: PathBuf,
    /// [`BeatmapSource::get_fingerprint`] of the files the rest came from.
    pub fingerprint: i32,
    pub hash: Option<String>,
    /// In seconds.
    pub song_length: Option<f32>,
}

impl BeatmapMetadata {
    pub fn new(path: PathBuf, fingerprint: i32) -> Self {
        BeatmapMetadata {
            path,
            fingerprint,
            hash: None,
            song_length: None,
        }
    }
}

/// Where metadata is kept. Put it in an `RwLock` to share it.
///
/// Implementations only store. [`Self::get_metadata`] and [`Self::update_metadata`]
/// check that an entry still matches the files. They take the beatmap's
/// fingerprint, so that nobody reads the disk while the cache is locked.
pub trait SongCache: Send + Sync {
    fn clear_cache(&mut self);

    /// Forgets one beatmap.
    fn reset_song_cache(&mut self, path: &Path);

    fn cache_song(&mut self, song: BeatmapMetadata);

    fn cache_songs(&mut self, songs: Vec<BeatmapMetadata>) {
        for song in songs {
            self.cache_song(song);
        }
    }

    fn get_cached_song(&self, path: &Path) -> Option<BeatmapMetadata>;

    /// The beatmap's metadata. Blank if there is none, or if it was stored under
    /// another fingerprint, which means the files have changed since.
    fn get_metadata(&self, beatmap: &BeatmapSource, fingerprint: i32) -> BeatmapMetadata {
        let path = beatmap.get_real_path();
        self.get_cached_song(path)
            .filter(|song| song.fingerprint == fingerprint)
            .unwrap_or_else(|| BeatmapMetadata::new(path.to_owned(), fingerprint))
    }

    /// Changes the beatmap's metadata, starting from [`Self::get_metadata`].
    fn update_metadata(
        &mut self,
        beatmap: &BeatmapSource,
        fingerprint: i32,
        change: impl FnOnce(&mut BeatmapMetadata),
    ) {
        let mut song = self.get_metadata(beatmap, fingerprint);
        change(&mut song);
        self.cache_song(song);
    }

    /// Replaces the contents with what was saved. Returns false if any of it was
    /// malformed.
    fn reload_cache(&mut self) -> io::Result<bool> {
        Ok(true)
    }

    fn save_cache(&self) -> io::Result<()> {
        Ok(())
    }
}
