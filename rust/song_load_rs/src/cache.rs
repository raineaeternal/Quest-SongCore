//! Port of `src/Utils/Cache.cpp` and `GetDirectoryHash` in
//! `src/Utils/Hashing.cpp` on `main`.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::RwLock;
use std::time::UNIX_EPOCH;

use serde_json::{Map, Number, Value};

pub const CACHE_PATH: &str =
    "/sdcard/ModData/com.beatgames.beatsaber/Mods/SongCore/CachedSongData.json";

#[derive(Clone, Debug, Default, PartialEq)]
pub struct CachedSongData {
    pub directory_hash: i32,
    pub sha1: Option<String>,
    pub song_duration: Option<f32>,
}

impl CachedSongData {
    fn serialize(&self) -> Value {
        let mut map = Map::new();
        map.insert("directoryHash".into(), self.directory_hash.into());
        if let Some(sha1) = &self.sha1 {
            map.insert("sha1".into(), sha1.clone().into());
        }
        if let Some(duration) = self.song_duration {
            // rapidjson stores a float member as a double.
            if let Some(number) = Number::from_f64(f64::from(duration)) {
                map.insert("songDuration".into(), Value::Number(number));
            }
        }
        Value::Object(map)
    }

    /// Fills the fields `value` has. Returns whether `directoryHash` was there.
    fn deserialize(&mut self, value: &Value) -> bool {
        let empty = Map::new();
        let map = value.as_object().unwrap_or(&empty);
        let mut found_everything = true;
        match map
            .get("directoryHash")
            .and_then(Value::as_i64)
            .and_then(|hash| i32::try_from(hash).ok())
        {
            Some(hash) => self.directory_hash = hash,
            None => found_everything = false,
        }
        if let Some(sha1) = map.get("sha1").and_then(Value::as_str) {
            self.sha1 = Some(sha1.to_owned());
        }
        // `IsFloat` only holds for numbers written with a fraction or exponent.
        if let Some(duration) = map.get("songDuration").filter(|value| value.is_f64()) {
            let duration = duration.as_f64().unwrap_or_default();
            if duration.abs() <= f64::from(f32::MAX) {
                self.song_duration = Some(duration as f32);
            }
        }
        found_everything
    }
}

/// `GetDirectoryHash`: XORs each file's size and modification time in seconds,
/// truncated to 32 bits. `None` for a missing directory or one with no files.
pub fn directory_hash(directory: &Path) -> Option<i32> {
    if !directory.is_dir() {
        return None;
    }
    let entries = std::fs::read_dir(directory).ok()?;
    let mut hash = 0i32;
    let mut has_file = false;
    for entry in entries.flatten() {
        // `is_directory` and `file_size` both follow symbolic links.
        let Ok(metadata) = std::fs::metadata(entry.path()) else {
            continue;
        };
        if metadata.is_dir() {
            continue;
        }
        has_file = true;
        let seconds = match metadata.modified().map(|time| time.duration_since(UNIX_EPOCH)) {
            Ok(Ok(since)) => since.as_secs() as i64,
            Ok(Err(before)) => -(before.duration().as_secs() as i64),
            Err(_) => 0,
        };
        hash ^= (metadata.len() ^ seconds as u64) as i32;
    }
    has_file.then_some(hash)
}

fn key(level: &Path) -> String {
    level.to_string_lossy().into_owned()
}

pub struct SongInfoCache {
    path: PathBuf,
    entries: RwLock<HashMap<String, CachedSongData>>,
}

impl SongInfoCache {
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self {
            path: path.into(),
            entries: RwLock::default(),
        }
    }

    /// `GetCachedInfo`: the cached entry while the directory is unchanged,
    /// otherwise a new entry holding only the directory hash.
    pub fn get(&self, level: &Path) -> Option<CachedSongData> {
        let directory_hash = directory_hash(level)?;
        let key = key(level);
        if let Some(entry) = self.entries.read().unwrap().get(&key)
            && entry.directory_hash == directory_hash
        {
            return Some(entry.clone());
        }
        let entry = CachedSongData {
            directory_hash,
            ..Default::default()
        };
        self.entries.write().unwrap().insert(key, entry.clone());
        Some(entry)
    }

    pub fn set(&self, level: &Path, data: CachedSongData) {
        self.entries.write().unwrap().insert(key(level), data);
    }

    pub fn remove(&self, level: &Path) {
        self.entries.write().unwrap().remove(&key(level));
    }

    pub fn clear(&self) {
        self.entries.write().unwrap().clear();
    }

    /// `SaveSongInfoCache`, dropping levels that no longer exist.
    pub fn save(&self) -> std::io::Result<()> {
        let mut doc = Map::new();
        for (level, data) in self.entries.read().unwrap().iter() {
            if !Path::new(level).exists() {
                continue;
            }
            doc.insert(level.clone(), data.serialize());
        }
        std::fs::write(&self.path, Value::Object(doc).to_string())
    }

    /// `LoadSongInfoCache`. `Err` carries the parse error to log.
    pub fn load(&self) -> Result<bool, Option<serde_json::Error>> {
        if !self.path.is_file() {
            return Err(None);
        }
        let bytes = std::fs::read(&self.path).map_err(|_| None)?;
        let doc: Value = serde_json::from_slice(&bytes).map_err(Some)?;
        let Value::Object(doc) = doc else {
            return Err(None);
        };

        let mut found_everything = true;
        let mut entries = self.entries.write().unwrap();
        entries.clear();
        for (level, value) in &doc {
            if !Path::new(level).exists() {
                continue;
            }
            if !entries.entry(level.clone()).or_default().deserialize(value) {
                found_everything = false;
            }
        }
        Ok(found_everything)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip() {
        let directory = std::env::temp_dir().join(format!("songcore-cache-{}", std::process::id()));
        let level = directory.join("level");
        std::fs::create_dir_all(&level).unwrap();
        std::fs::write(level.join("info.dat"), "{}").unwrap();

        let cache = SongInfoCache::new(directory.join("cache.json"));
        let mut entry = cache.get(&level).expect("level has a file");
        assert_eq!(entry.sha1, None);
        entry.sha1 = Some("ABC".into());
        entry.song_duration = Some(120.0);
        cache.set(&level, entry.clone());
        cache.save().unwrap();

        let text = std::fs::read_to_string(directory.join("cache.json")).unwrap();
        assert!(text.contains("\"songDuration\":120.0"), "{text}");

        let loaded = SongInfoCache::new(directory.join("cache.json"));
        assert!(matches!(loaded.load(), Ok(true)));
        assert_eq!(loaded.get(&level), Some(entry));
        std::fs::remove_dir_all(&directory).unwrap();
    }

    #[test]
    fn integer_duration_is_ignored() {
        let mut data = CachedSongData::default();
        let value: Value = serde_json::from_str(r#"{"directoryHash": 5, "songDuration": 120}"#).unwrap();
        assert!(data.deserialize(&value));
        assert_eq!(data.directory_hash, 5);
        assert_eq!(data.song_duration, None);
    }
}
