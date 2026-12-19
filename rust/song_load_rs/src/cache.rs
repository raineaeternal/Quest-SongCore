//! Hashes and lengths kept between launches, keyed by level folder.
//!
//! An entry is valid while the folder's files keep their sizes and
//! modification times.

use std::collections::HashMap;
use std::fs;
use std::io;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::{PoisonError, RwLock, RwLockReadGuard, RwLockWriteGuard};

use serde_json::{Map, Number, Value};

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Entry {
    pub directory_hash: i32,
    pub sha1: Option<String>,
    pub duration: Option<f32>,
}

impl Entry {
    fn to_json(&self) -> Value {
        let mut json = Map::new();
        json.insert("directoryHash".into(), self.directory_hash.into());
        if let Some(sha1) = &self.sha1 {
            json.insert("sha1".into(), sha1.as_str().into());
        }
        // JSON has no NaN or infinity; leave those out to be computed again.
        if let Some(duration) = self.duration.and_then(|d| Number::from_f64(d.into())) {
            json.insert("songDuration".into(), duration.into());
        }
        json.into()
    }

    fn from_json(json: &Value) -> Option<Self> {
        Some(Entry {
            directory_hash: json.get("directoryHash")?.as_i64()?.try_into().ok()?,
            sha1: json.get("sha1").and_then(Value::as_str).map(str::to_owned),
            duration: json
                .get("songDuration")
                .and_then(Value::as_f64)
                .map(|duration| duration as f32),
        })
    }
}

/// XOR of every file's size and modification time in seconds, not recursive.
/// `None` without any files or if the folder cannot be read.
pub fn directory_hash(directory: &Path) -> Option<i32> {
    let mut hash = None;
    for entry in fs::read_dir(directory).ok()? {
        let file = fs::metadata(entry.ok()?.path()).ok()?;
        if !file.is_dir() {
            let value = file.size() as i32 ^ file.mtime() as i32;
            hash = Some(hash.unwrap_or(0) ^ value);
        }
    }
    hash
}

#[derive(Default)]
pub struct Cache(RwLock<HashMap<PathBuf, Entry>>);

impl Cache {
    // A panic cannot leave the map half written, so poisoning is ignored.
    fn read(&self) -> RwLockReadGuard<'_, HashMap<PathBuf, Entry>> {
        self.0.read().unwrap_or_else(PoisonError::into_inner)
    }

    fn write(&self) -> RwLockWriteGuard<'_, HashMap<PathBuf, Entry>> {
        self.0.write().unwrap_or_else(PoisonError::into_inner)
    }

    /// The level's entry, empty if it is new or its files changed. `None` if the
    /// folder has no hash.
    pub fn get(&self, level: &Path) -> Option<Entry> {
        let directory_hash = directory_hash(level)?;
        let cached = self.read().get(level).cloned();
        Some(
            cached
                .filter(|entry| entry.directory_hash == directory_hash)
                .unwrap_or(Entry {
                    directory_hash,
                    ..Entry::default()
                }),
        )
    }

    /// Changes the level's entry. `directory_hash` is the one from [`Cache::get`];
    /// anything stored under another hash is stale and dropped.
    pub fn update(&self, level: &Path, directory_hash: i32, change: impl FnOnce(&mut Entry)) {
        let mut entries = self.write();
        let entry = entries.entry(level.to_owned()).or_default();
        if entry.directory_hash != directory_hash {
            *entry = Entry {
                directory_hash,
                ..Entry::default()
            };
        }
        change(entry);
    }

    /// Replaces the contents with the file's, skipping levels that no longer
    /// exist. Returns false if any entry was malformed.
    pub fn load(&self, file: &Path) -> io::Result<bool> {
        let json: Map<String, Value> = serde_json::from_slice(&fs::read(file)?)?;
        let mut complete = true;
        let mut loaded = HashMap::new();
        for (level, value) in json {
            let level = PathBuf::from(level);
            if !level.exists() {
                continue;
            }
            match Entry::from_json(&value) {
                Some(entry) => {
                    loaded.insert(level, entry);
                }
                None => complete = false,
            }
        }
        *self.write() = loaded;
        Ok(complete)
    }

    /// Writes every level that still exists.
    pub fn save(&self, file: &Path) -> io::Result<()> {
        let entries = self.read().clone();
        let json: Map<String, Value> = entries
            .iter()
            .filter(|(level, _)| level.exists())
            .filter_map(|(level, entry)| Some((level.to_str()?.to_owned(), entry.to_json())))
            .collect();
        fs::write(file, serde_json::to_vec(&json)?)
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
        let cache = Cache::default();
        cache.update(&level.0, 5, |entry| {
            entry.sha1 = Some("AB".into());
            entry.duration = Some(120.0);
        });
        cache.update(Path::new("/nonexistent"), 1, |_| {});
        cache.save(&file).unwrap();

        let loaded = Cache::default();
        assert!(loaded.load(&file).unwrap());
        assert_eq!(
            *loaded.read(),
            HashMap::from([(
                level.0.clone(),
                Entry {
                    directory_hash: 5,
                    sha1: Some("AB".into()),
                    duration: Some(120.0)
                },
            )])
        );
    }

    #[test]
    fn reads_what_the_cpp_version_wrote() {
        let level = Folder::new("cache-cpp", &[]);
        let file = level.0.join("cache.json");
        let path = level.0.to_str().unwrap();
        fs::write(&file, format!(
            r#"{{"{path}":{{"directoryHash":-7,"sha1":"AB","songDuration":123.45600128173828}}}}"#
        )).unwrap();
        let cache = Cache::default();
        assert!(cache.load(&file).unwrap());
        let entry = cache.read()[&level.0].clone();
        assert_eq!(
            entry,
            Entry {
                directory_hash: -7,
                sha1: Some("AB".into()),
                duration: Some(123.456)
            }
        );
    }

    #[test]
    fn reports_bad_files() {
        let level = Folder::new("cache-bad", &[]);
        let file = level.0.join("cache.json");
        let cache = Cache::default();
        assert!(cache.load(&file).is_err());
        fs::write(&file, "{").unwrap();
        assert!(cache.load(&file).is_err());
        fs::write(&file, format!(r#"{{"{}":{{}}}}"#, level.0.display())).unwrap();
        assert!(!cache.load(&file).unwrap());
    }

    #[test]
    fn changed_files_invalidate_the_entry() {
        let level = Folder::new("cache-stale", &["a"]);
        let cache = Cache::default();
        let hash = cache.get(&level.0).unwrap().directory_hash;
        cache.update(&level.0, hash, |entry| entry.duration = Some(1.0));
        assert_eq!(cache.get(&level.0).unwrap().duration, Some(1.0));
        fs::write(level.0.join("a"), "longer").unwrap();
        assert_eq!(cache.get(&level.0).unwrap().duration, None);
    }

    #[test]
    fn folder_without_files_has_no_hash() {
        let level = Folder::new("cache-empty", &[]);
        fs::create_dir(level.0.join("folder")).unwrap();
        assert_eq!(directory_hash(&level.0), None);
        assert_eq!(directory_hash(Path::new("/nonexistent")), None);
    }
}
