//! Finding levels on disk, and looking up the loaded ones.

use std::collections::HashMap;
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

/// The levels at one moment. Never changed, only replaced by a new one.
struct Levels<T> {
    /// Sorted by path, with those that are not WIP first.
    all: Vec<Arc<T>>,
    /// By the path they were loaded from.
    // TODO: Consider a binary search in a sorted `all` instead, to save memory. It
    // is only fast if paths are compared as bytes, which needs one spelling of each.
    by_path: HashMap<PathBuf, Arc<T>>,
    /// By lowercase ID.
    by_id: HashMap<String, Arc<T>>,
}

impl<T: AsRef<Level>> Levels<T> {
    /// Of several levels from one path, keeps the last.
    fn new(levels: impl IntoIterator<Item = Arc<T>>) -> Self {
        let by_path: HashMap<_, _> = levels
            .into_iter()
            .map(|level| (level.as_ref().as_ref().path.clone(), level))
            .collect();
        let mut all: Vec<_> = by_path.values().cloned().collect();
        all.sort_by(|a, b| {
            let (a, b) = (a.as_ref().as_ref(), b.as_ref().as_ref());
            (a.wip, &a.path).cmp(&(b.wip, &b.path))
        });

        let by_id = all
            .iter()
            .map(|level| (level.as_ref().as_ref().id.to_ascii_lowercase(), level.clone()))
            .collect();
        Levels { all, by_path, by_id }
    }
}

/// The loaded levels. `T` is a [`Level`] and what the caller keeps with it.
///
/// Every function locks it for its own duration only.
pub struct Library<T>(RwLock<Levels<T>>);

impl<T: AsRef<Level>> Default for Library<T> {
    fn default() -> Self {
        Library(RwLock::new(Levels::new([])))
    }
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
        self.read().all.clone()
    }

    /// Whether a level was loaded from `path`.
    pub fn contains(&self, path: &Path) -> bool {
        self.read().by_path.contains_key(path)
    }

    /// The level loaded from `path`, or else the one whose files are there.
    pub fn by_path(&self, path: &Path) -> Option<Arc<T>> {
        let levels = self.read();
        let in_folder = || levels.all.iter().find(|level| level.as_ref().as_ref().folder == path);
        levels.by_path.get(path).or_else(in_folder).cloned()
    }

    /// Ignores case, as does [`Library::by_hash`].
    pub fn by_id(&self, id: &str) -> Option<Arc<T>> {
        self.read().by_id.get(&id.to_ascii_lowercase()).cloned()
    }

    /// A WIP level wins over a normal one with the same hash.
    pub fn by_hash(&self, hash: &str) -> Option<Arc<T>> {
        let id = format!("custom_level_{hash}").to_ascii_lowercase();
        let levels = self.read();
        let wip = levels.by_id.get(&format!("{id} wip"));
        wip.or_else(|| levels.by_id.get(&id)).cloned()
    }

    /// Forgets the levels it has, and keeps these.
    pub fn replace(&self, levels: Vec<Arc<T>>) {
        // Made before locking.
        let levels = Levels::new(levels);
        *self.write() = levels;
    }

    pub fn add(&self, levels: Vec<Arc<T>>) {
        let mut library = self.write();
        *library = Levels::new(library.all.iter().cloned().chain(levels));
    }

    /// Forgets the level loaded from `path`.
    pub fn remove(&self, path: &Path) {
        let mut library = self.write();
        if library.by_path.contains_key(path) {
            let others = library.all.iter().filter(|level| level.as_ref().as_ref().path != path);
            *library = Levels::new(others.cloned());
        }
    }
}
