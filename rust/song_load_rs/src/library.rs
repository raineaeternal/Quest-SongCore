//! Finding levels on disk, and looking up the loaded ones.

use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use crate::beatmap::BeatmapSource;

/// Why a path in a level folder was left out.
#[derive(Debug)]
pub enum Skipped {
    NoInfo,
    Unreadable(io::Error),
}

/// Whether zips are levels. Off until zipped levels are tested on a headset;
/// [`BeatmapSource`] can already read them.
const FIND_ZIPS: bool = false;

/// The level folders anywhere in `root`, as `CollectLevels` found them, and
/// zips if [`FIND_ZIPS`] is set. `skipped` gets every other folder, and what
/// could not be read.
///
/// Symlinked folders can be levels, but are not searched.
pub fn find_levels(
    root: &Path,
    skipped: &mut impl FnMut(&Path, Skipped),
) -> io::Result<Vec<PathBuf>> {
    let mut levels = Vec::new();
    search(root, false, &mut levels, skipped)?;
    Ok(levels)
}

/// `in_level` is whether `folder` is, or is inside, a level. Editors leave zips
/// there, and those are not separate levels.
fn search(
    folder: &Path,
    in_level: bool,
    levels: &mut Vec<PathBuf>,
    skipped: &mut impl FnMut(&Path, Skipped),
) -> io::Result<()> {
    for entry in fs::read_dir(folder)? {
        let entry = match entry {
            Ok(entry) => entry,
            Err(error) => {
                skipped(folder, Skipped::Unreadable(error));
                continue;
            }
        };
        let path = entry.path();
        if !path.is_dir() {
            let is_zip = path
                .extension()
                .is_some_and(|extension| extension.eq_ignore_ascii_case("zip"));
            if FIND_ZIPS && is_zip && !in_level && path.is_file() {
                levels.push(path);
            }
            continue;
        }

        let source = BeatmapSource::Directory(path);
        let has_info = source.get_info_dat_name().is_some();
        let path = source.get_real_path();
        // Editors' backups. Their subfolders are still searched.
        let is_autosaves = path.as_os_str().as_encoded_bytes().ends_with(b"autosaves");
        if !is_autosaves {
            if has_info {
                levels.push(path.to_owned());
            } else {
                skipped(path, Skipped::NoInfo);
            }
        }
        if !path.is_symlink()
            && let Err(error) = search(path, in_level || has_info, levels, skipped)
        {
            skipped(path, Skipped::Unreadable(error));
        }
    }
    Ok(())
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

impl<T> Level<T> {
    /// The same level, with another object.
    pub fn map<U>(self, change: impl FnOnce(T) -> U) -> Level<U> {
        Level {
            id: self.id,
            folder: self.folder,
            wip: self.wip,
            object: change(self.object),
        }
    }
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
