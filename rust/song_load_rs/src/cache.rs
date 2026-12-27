//! Hashes and lengths kept between launches, keyed by the beatmap's path.

mod file_cache;
mod mem_cache;

use std::io;
use std::path::{Path, PathBuf};
use std::sync::RwLock;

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
/// Implementations only store. [`get_metadata`] and [`update_metadata`] check
/// that an entry still matches the files.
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

    /// Replaces the contents with what was saved. Returns false if any of it was
    /// malformed.
    fn reload_cache(&mut self) -> io::Result<bool> {
        Ok(true)
    }

    /// `is_known` is whether the caller has just seen a beatmap, which saves
    /// checking that it still exists.
    fn save_cache(&self, _is_known: &dyn Fn(&Path) -> bool) -> io::Result<()> {
        Ok(())
    }
}

/// The beatmap's entry, or a blank one if there is none or it was stored under
/// another fingerprint, which means the files have changed since.
fn get_or_new(
    cache: &(impl SongCache + ?Sized),
    beatmap: &BeatmapSource,
    fingerprint: i32,
) -> BeatmapMetadata {
    let path = beatmap.get_real_path();
    cache
        .get_cached_song(path)
        .filter(|song| song.fingerprint == fingerprint)
        .unwrap_or_else(|| BeatmapMetadata::new(path.to_owned(), fingerprint))
}

/// The beatmap's metadata, empty if it is new or its files changed. `None` if it
/// has no fingerprint.
pub fn get_metadata<C: SongCache + ?Sized>(
    cache: &RwLock<C>,
    beatmap: &BeatmapSource,
) -> Option<BeatmapMetadata> {
    let fingerprint = beatmap.get_fingerprint()?;
    let cache = cache.read().expect("the cache lock is never poisoned");
    Some(get_or_new(&*cache, beatmap, fingerprint))
}

/// Changes the beatmap's metadata. `fingerprint` is the one from
/// [`get_metadata`]; anything stored under another is stale and dropped.
pub fn update_metadata<C: SongCache + ?Sized>(
    cache: &RwLock<C>,
    beatmap: &BeatmapSource,
    fingerprint: i32,
    change: impl FnOnce(&mut BeatmapMetadata),
) {
    let mut cache = cache.write().expect("the cache lock is never poisoned");
    let mut song = get_or_new(&*cache, beatmap, fingerprint);
    change(&mut song);
    cache.cache_song(song);
}
