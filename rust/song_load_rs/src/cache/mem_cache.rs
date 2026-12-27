use std::collections::HashMap;
use std::path::{Path, PathBuf};

use super::{BeatmapMetadata, SongCache};

/// Keeps metadata until the process ends.
#[derive(Debug, Default)]
pub struct MemCache(HashMap<PathBuf, BeatmapMetadata>);

impl MemCache {
    pub fn songs(&self) -> impl Iterator<Item = &BeatmapMetadata> {
        self.0.values()
    }
}

impl SongCache for MemCache {
    fn clear_cache(&mut self) {
        self.0.clear();
    }

    fn reset_song_cache(&mut self, path: &Path) {
        self.0.remove(path);
    }

    fn cache_song(&mut self, song: BeatmapMetadata) {
        self.0.insert(song.path.clone(), song);
    }

    fn get_cached_song(&self, path: &Path) -> Option<BeatmapMetadata> {
        self.0.get(path).cloned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stores_resets_and_clears() {
        let song = |path: &str| BeatmapMetadata::new(path.into(), 1);
        let mut cache = MemCache::default();
        cache.cache_songs(vec![song("a"), song("b"), song("c")]);
        assert_eq!(cache.get_cached_song(Path::new("a")), Some(song("a")));
        cache.reset_song_cache(Path::new("a"));
        assert_eq!(cache.get_cached_song(Path::new("a")), None);
        assert_eq!(cache.songs().count(), 2);
        cache.clear_cache();
        assert_eq!(cache.songs().count(), 0);
    }
}
