//! Finding levels on disk, and looking up the loaded ones.

use std::collections::{BTreeMap, HashMap};
use std::path::{Component, Path, PathBuf};

mod find;

pub use find::{Skipped, read_level_paths_in_folder, read_level_paths_in_root};

/// A folder of levels, and whether they are WIP.
pub type Root = (PathBuf, bool);

/// Spells `path` as a search of `roots` would, with whether levels there are
/// WIP. `None` if it is in none of them.
pub fn resolve_in_roots(roots: &[Root], path: &Path) -> Option<(PathBuf, bool)> {
    roots.iter().find_map(|(root, wip)| {
        let rest = path.strip_prefix(root).ok()?;
        let is_plain = |part| matches!(part, Component::Normal(_));
        if !rest.components().all(is_plain) {
            return None;
        }
        let mut resolved = root.clone();
        resolved.extend(rest.components());
        Some((resolved, *wip))
    })
}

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
        library.update_levels(|_| false, levels);
        library
    }
}

impl<T> Library<T> {
    fn update_lookups(&mut self) {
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
    pub fn read_by_path(&self, path: &Path) -> Option<(&Path, &Level<T>)> {
        self.read_entry(path)
            .or_else(|| self.iter().find(|(_, level)| level.folder == path))
    }

    /// Ignores case, as does [`Library::read_by_hash`].
    pub fn read_by_id(&self, id: &str) -> Option<(&Path, &Level<T>)> {
        self.read_entry(self.ids.get(&id.to_ascii_lowercase())?)
    }

    pub fn read_by_hash(&self, hash: &str) -> Option<(&Path, &Level<T>)> {
        self.read_entry(self.hashes.get(&hash.to_ascii_lowercase())?)
    }

    fn read_entry(&self, path: &Path) -> Option<(&Path, &Level<T>)> {
        self.levels
            .get_key_value(path)
            .map(|(path, level)| (path.as_path(), level))
    }

    /// Forgets the levels loaded from paths that are `outdated`, then adds `levels`.
    pub fn update_levels(
        &mut self,
        outdated: impl Fn(&Path) -> bool,
        levels: impl IntoIterator<Item = (PathBuf, Level<T>)>,
    ) {
        self.levels.retain(|path, _| !outdated(path));
        self.levels.extend(levels);
        self.update_lookups();
    }

    /// Forgets the level loaded from `path`. Its files stay.
    pub fn delete(&mut self, path: &Path) -> Option<Level<T>> {
        let level = self.levels.remove(path)?;
        self.update_lookups();
        Some(level)
    }
}
