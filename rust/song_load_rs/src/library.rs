//! Finding levels on disk, and looking up the loaded ones.

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};

mod find;

pub use find::{Skipped, find_levels};

/// The hash in a custom level's ID. Any other ID is returned as it is.
pub fn hash_from_level_id(id: &str) -> &str {
    id.strip_prefix("custom_level_")
        .map_or(id, |rest| rest.split(' ').next().unwrap_or(rest))
}

/// A loaded level.
#[derive(Clone, Debug, PartialEq)]
pub struct Level<T> {
    pub id: String,
    /// Where the game reads its files. For a zip that is the unpacked copy.
    pub folder: PathBuf,
    pub wip: bool,
    /// The game's object.
    pub object: T,
}

/// The loaded levels, keyed by the folder or zip they came from.
#[derive(Debug)]
pub struct Library<T> {
    levels: BTreeMap<PathBuf, Level<T>>,
    /// Paths by lowercase ID and hash.
    ids: HashMap<String, PathBuf>,
    hashes: HashMap<String, PathBuf>,
}

impl<T> Default for Library<T> {
    fn default() -> Self {
        Library {
            levels: BTreeMap::new(),
            ids: HashMap::new(),
            hashes: HashMap::new(),
        }
    }
}

impl<T> FromIterator<(PathBuf, Level<T>)> for Library<T> {
    fn from_iter<I: IntoIterator<Item = (PathBuf, Level<T>)>>(levels: I) -> Self {
        let mut library = Library::default();
        library.extend(levels);
        library
    }
}

impl<T> Extend<(PathBuf, Level<T>)> for Library<T> {
    fn extend<I: IntoIterator<Item = (PathBuf, Level<T>)>>(&mut self, levels: I) {
        self.levels.extend(levels);
        self.index();
    }
}

impl<T> Library<T> {
    fn index(&mut self) {
        let (mut ids, mut hashes) = (HashMap::new(), HashMap::new());
        // WIP levels come last, so they win when both have the same hash.
        for (path, level) in self.iter() {
            let id = level.id.to_ascii_lowercase();
            hashes.insert(hash_from_level_id(&id).to_owned(), path.to_owned());
            ids.insert(id, path.to_owned());
        }
        self.ids = ids;
        self.hashes = hashes;
    }

    /// Levels that are not WIP come first.
    pub fn iter(&self) -> impl Iterator<Item = (&Path, &Level<T>)> {
        [false, true].into_iter().flat_map(|wip| {
            self.levels
                .iter()
                .filter(move |(_, level)| level.wip == wip)
                .map(|(path, level)| (path.as_path(), level))
        })
    }

    /// Whether a level was loaded from `path`.
    pub fn contains(&self, path: &Path) -> bool {
        self.levels.contains_key(path)
    }

    /// The level loaded from `path`, or else the one whose files are there,
    /// with the path it was loaded from.
    pub fn by_path(&self, path: &Path) -> Option<(&Path, &Level<T>)> {
        self.loaded_from(path)
            .or_else(|| self.iter().find(|(_, level)| level.folder == path))
    }

    /// Ignores case, as does [`Library::by_hash`].
    pub fn by_id(&self, id: &str) -> Option<(&Path, &Level<T>)> {
        self.loaded_from(self.ids.get(&id.to_ascii_lowercase())?)
    }

    pub fn by_hash(&self, hash: &str) -> Option<(&Path, &Level<T>)> {
        self.loaded_from(self.hashes.get(&hash.to_ascii_lowercase())?)
    }

    fn loaded_from(&self, path: &Path) -> Option<(&Path, &Level<T>)> {
        self.levels
            .get_key_value(path)
            .map(|(path, level)| (path.as_path(), level))
    }

    /// Removes the level loaded from `path`.
    pub fn remove(&mut self, path: &Path) -> Option<Level<T>> {
        let level = self.levels.remove(path)?;
        self.index();
        Some(level)
    }
}
