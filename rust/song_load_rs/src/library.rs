//! Finding levels on disk, and looking up the loaded ones.

use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Arc, RwLock, RwLockReadGuard, RwLockWriteGuard};

use crate::beatmap::BeatmapSource;
use crate::load::Level;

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

struct Levels<T> {
    /// By the path they were loaded from.
    levels: BTreeMap<PathBuf, Arc<T>>,
    /// Paths by lowercase ID and hash.
    ids: HashMap<String, PathBuf>,
    hashes: HashMap<String, PathBuf>,
}

impl<T: AsRef<Level>> Levels<T> {
    fn new(levels: BTreeMap<PathBuf, Arc<T>>) -> Self {
        let mut levels = Levels {
            levels,
            ids: HashMap::new(),
            hashes: HashMap::new(),
        };
        levels.index();
        levels
    }

    fn index(&mut self) {
        let (mut ids, mut hashes) = (HashMap::new(), HashMap::new());
        // WIP levels come last, so they win when both have the same hash.
        for level in self.iter() {
            let level = level.as_ref().as_ref();
            let id = level.id.to_ascii_lowercase();
            hashes.insert(hash_from_level_id(&id).to_owned(), level.path.clone());
            ids.insert(id, level.path.clone());
        }
        self.ids = ids;
        self.hashes = hashes;
    }

    /// Levels that are not WIP come first.
    fn iter(&self) -> impl Iterator<Item = &Arc<T>> {
        [false, true].into_iter().flat_map(|wip| {
            let levels = self.levels.values();
            levels.filter(move |level| level.as_ref().as_ref().wip == wip)
        })
    }
}

/// The loaded levels. `T` is a [`Level`] and what the caller keeps with it.
///
/// Every function locks it for its own duration only.
pub struct Library<T>(RwLock<Levels<T>>);

impl<T: AsRef<Level>> Default for Library<T> {
    fn default() -> Self {
        Library(RwLock::new(Levels::new(BTreeMap::new())))
    }
}

fn by_path<T: AsRef<Level>>(levels: Vec<Arc<T>>) -> impl Iterator<Item = (PathBuf, Arc<T>)> {
    let levels = levels.into_iter();
    levels.map(|level| (level.as_ref().as_ref().path.clone(), level))
}

impl<T: AsRef<Level>> Library<T> {
    // No guard may leave this file. A second read lock on the same thread hangs
    // if another thread waits to write.

    fn read(&self) -> RwLockReadGuard<'_, Levels<T>> {
        self.0.read().expect("the library lock is never poisoned")
    }

    fn write(&self) -> RwLockWriteGuard<'_, Levels<T>> {
        self.0.write().expect("the library lock is never poisoned")
    }

    /// Every level, with those that are not WIP first.
    pub fn all(&self) -> Vec<Arc<T>> {
        self.read().iter().cloned().collect()
    }

    /// Whether a level was loaded from `path`.
    pub fn contains(&self, path: &Path) -> bool {
        self.read().levels.contains_key(path)
    }

    /// The level loaded from `path`, or else the one whose files are there.
    pub fn by_path(&self, path: &Path) -> Option<Arc<T>> {
        let levels = self.read();
        let level = levels.levels.get(path);
        level
            .or_else(|| levels.iter().find(|level| level.as_ref().as_ref().folder == path))
            .cloned()
    }

    /// Ignores case, as does [`Library::by_hash`].
    pub fn by_id(&self, id: &str) -> Option<Arc<T>> {
        let levels = self.read();
        let path = levels.ids.get(&id.to_ascii_lowercase())?;
        levels.levels.get(path).cloned()
    }

    pub fn by_hash(&self, hash: &str) -> Option<Arc<T>> {
        let levels = self.read();
        let path = levels.hashes.get(&hash.to_ascii_lowercase())?;
        levels.levels.get(path).cloned()
    }

    /// Forgets the levels it has, and keeps these.
    pub fn replace(&self, levels: Vec<Arc<T>>) {
        // Indexed before locking.
        let levels = Levels::new(by_path(levels).collect());
        *self.write() = levels;
    }

    pub fn add(&self, levels: Vec<Arc<T>>) {
        let mut library = self.write();
        library.levels.extend(by_path(levels));
        library.index();
    }

    /// Forgets the level loaded from `path`.
    pub fn remove(&self, path: &Path) {
        let mut library = self.write();
        if library.levels.remove(path).is_some() {
            library.index();
        }
    }
}
