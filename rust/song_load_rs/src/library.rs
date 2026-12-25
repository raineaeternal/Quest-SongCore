//! Looking up the loaded levels.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use crate::level::Level;

/// The levels at one moment. Immutable, only replaced by a new one, so the
/// answers of one library always fit together. `T` is a [`Level`] and what the caller
/// keeps with it.
#[derive(Debug)]
pub struct Library<T> {
    /// Sorted by path, with those that are not WIP first.
    all: Vec<Arc<T>>,
    /// By the path they were loaded from.
    // TODO: A level that is not on disk needs another key, also in the C ABI.
    // TODO: Consider a binary search in a sorted `all` instead, to save memory. It
    // is only fast if paths are compared as bytes, which needs one spelling of each.
    by_path: HashMap<PathBuf, Arc<T>>,
    /// By lowercase ID.
    by_id: HashMap<String, Arc<T>>,
}

impl<T> Default for Library<T> {
    fn default() -> Self {
        Library { all: Vec::new(), by_path: HashMap::new(), by_id: HashMap::new() }
    }
}

impl<T: AsRef<Level>> Library<T> {
    /// Of several levels from one path, keeps the last.
    pub fn new(levels: impl IntoIterator<Item = Arc<T>>) -> Self {
        let by_path: HashMap<_, _> = levels
            .into_iter()
            .map(|level| (level.as_ref().as_ref().path.clone(), level))
            .collect();
        // get all 
        let mut all: Vec<_> = by_path.values().cloned().collect();
        all.sort_by(|a, b| {
            let (a, b) = (a.as_ref().as_ref(), b.as_ref().as_ref());
            (a.wip, &a.path).cmp(&(b.wip, &b.path))
        });

        let by_id = all
            .iter()
            .map(|level| (level.as_ref().as_ref().id.to_ascii_lowercase(), level.clone()))
            .collect();
        Library { all, by_path, by_id }
    }

    /// Every level, with those that are not WIP first.
    pub fn all(&self) -> &[Arc<T>] {
        &self.all
    }

    /// The level loaded from `path`.
    pub fn loaded_from(&self, path: &Path) -> Option<&Arc<T>> {
        self.by_path.get(path)
    }

    /// The level loaded from `path`, or else the one whose files are there.
    pub fn by_path(&self, path: &Path) -> Option<&Arc<T>> {
        let in_folder = || self.all.iter().find(|level| level.as_ref().as_ref().folder == path);
        self.by_path.get(path).or_else(in_folder)
    }

    /// Ignores case, as does [`Library::by_hash`].
    pub fn by_id(&self, id: &str) -> Option<&Arc<T>> {
        self.by_id.get(&id.to_ascii_lowercase())
    }

    /// A WIP level wins over a normal one with the same hash.
    pub fn by_hash(&self, hash: &str) -> Option<&Arc<T>> {
        let id = format!("custom_level_{hash}").to_ascii_lowercase();
        self.by_id.get(&format!("{id} wip")).or_else(|| self.by_id.get(&id))
    }
}

/// The hash in a custom level's ID. Any other ID is returned as it is.
pub fn hash_from_level_id(id: &str) -> &str {
    id.strip_prefix("custom_level_")
        .map_or(id, |rest| rest.split(' ').next().unwrap_or(rest))
}
