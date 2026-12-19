use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use serde_json::{Map, Number, Value};

use super::{BeatmapMetadata, MemCache, SongCache};

/// A [`MemCache`] that can be saved to a JSON file, in the format the C++
/// version used.
#[derive(Debug)]
pub struct FileCache {
    path: PathBuf,
    mem_cache: MemCache,
}

impl FileCache {
    /// Starts empty. [`SongCache::reload_cache`] reads the file.
    pub fn new(path: impl Into<PathBuf>) -> Self {
        FileCache {
            path: path.into(),
            mem_cache: MemCache::default(),
        }
    }
}

impl BeatmapMetadata {
    fn to_json(&self) -> Value {
        let mut json = Map::new();
        json.insert("directoryHash".into(), self.fingerprint.into());
        if let Some(hash) = &self.hash {
            json.insert("sha1".into(), hash.as_str().into());
        }
        // JSON has no NaN or infinity; leave those out to be computed again.
        if let Some(length) = self.song_length.and_then(|l| Number::from_f64(l.into())) {
            json.insert("songDuration".into(), length.into());
        }
        json.into()
    }

    fn from_json(path: PathBuf, json: &Value) -> Option<Self> {
        Some(BeatmapMetadata {
            path,
            fingerprint: json.get("directoryHash")?.as_i64()?.try_into().ok()?,
            hash: json.get("sha1").and_then(Value::as_str).map(str::to_owned),
            song_length: json
                .get("songDuration")
                .and_then(Value::as_f64)
                .map(|length| length as f32),
        })
    }
}

impl SongCache for FileCache {
    fn clear_cache(&mut self) {
        self.mem_cache.clear_cache();
    }

    fn reset_song_cache(&mut self, path: &Path) {
        self.mem_cache.reset_song_cache(path);
    }

    fn cache_song(&mut self, song: BeatmapMetadata) {
        self.mem_cache.cache_song(song);
    }

    fn get_cached_song(&self, path: &Path) -> Option<BeatmapMetadata> {
        self.mem_cache.get_cached_song(path)
    }

    /// Skips beatmaps that no longer exist.
    fn reload_cache(&mut self) -> io::Result<bool> {
        let json: Map<String, Value> = serde_json::from_slice(&fs::read(&self.path)?)?;
        let mut complete = true;
        let mut loaded = MemCache::default();
        for (path, value) in json {
            let path = PathBuf::from(path);
            if !path.exists() {
                continue;
            }
            match BeatmapMetadata::from_json(path, &value) {
                Some(song) => loaded.cache_song(song),
                None => complete = false,
            }
        }
        self.mem_cache = loaded;
        Ok(complete)
    }

    /// Writes every beatmap that still exists.
    fn save_cache(&self) -> io::Result<()> {
        let json: Map<String, Value> = self
            .mem_cache
            .songs()
            .filter(|song| song.path.exists())
            .filter_map(|song| Some((song.path.to_str()?.to_owned(), song.to_json())))
            .collect();
        fs::write(&self.path, serde_json::to_vec(&json)?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::Folder;

    #[test]
    fn survives_save_and_load() {
        let level = Folder::new("cache-round-trip", &["a"]);
        let file = level.0.join("cache.json");
        let song = BeatmapMetadata {
            path: level.0.clone(),
            fingerprint: 5,
            hash: Some("AB".into()),
            song_length: Some(120.0),
        };
        let mut cache = FileCache::new(&file);
        cache.cache_song(song.clone());
        cache.cache_song(BeatmapMetadata::new("/nonexistent".into(), 1));
        cache.save_cache().unwrap();

        let mut loaded = FileCache::new(&file);
        assert!(loaded.reload_cache().unwrap());
        assert_eq!(loaded.mem_cache.songs().collect::<Vec<_>>(), [&song]);
    }

    #[test]
    fn reads_what_the_cpp_version_wrote() {
        let level = Folder::new("cache-cpp", &[]);
        let file = level.0.join("cache.json");
        let path = level.0.to_str().unwrap();
        fs::write(&file, format!(
            r#"{{"{path}":{{"directoryHash":-7,"sha1":"AB","songDuration":123.45600128173828}}}}"#
        )).unwrap();
        let mut cache = FileCache::new(&file);
        assert!(cache.reload_cache().unwrap());
        assert_eq!(
            cache.get_cached_song(&level.0),
            Some(BeatmapMetadata {
                path: level.0.clone(),
                fingerprint: -7,
                hash: Some("AB".into()),
                song_length: Some(123.456)
            })
        );
    }

    #[test]
    fn reports_bad_files() {
        let level = Folder::new("cache-bad", &[]);
        let file = level.0.join("cache.json");
        let mut cache = FileCache::new(&file);
        assert!(cache.reload_cache().is_err());
        fs::write(&file, "{").unwrap();
        assert!(cache.reload_cache().is_err());
        fs::write(&file, format!(r#"{{"{}":{{}}}}"#, level.0.display())).unwrap();
        assert!(!cache.reload_cache().unwrap());
    }
}
