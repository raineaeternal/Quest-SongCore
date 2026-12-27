//! The list of loaded levels, and looking them up.

use std::path::Path;
use std::sync::{LazyLock, RwLock, RwLockReadGuard, RwLockWriteGuard};

use song_load_rs::library::Library;

use super::{Level, LevelObject, Located};

static LIBRARY: LazyLock<RwLock<Library<LevelObject>>> = LazyLock::new(RwLock::default);

/// Do not look levels up while holding this. A second read lock on the same
/// thread hangs if a refresh or deletion waits to write.
pub(super) fn read_library() -> RwLockReadGuard<'static, Library<LevelObject>> {
    LIBRARY.read().expect("the library lock is never poisoned")
}

pub(super) fn write_library() -> RwLockWriteGuard<'static, Library<LevelObject>> {
    LIBRARY.write().expect("the library lock is never poisoned")
}

fn to_located((path, level): (&Path, &Level)) -> Located {
    (path.to_owned(), level.clone())
}

/// The loaded levels, with those that are not WIP first.
pub fn read_levels() -> Vec<Located> {
    read_library().iter().map(to_located).collect()
}

/// The level loaded from `path`, or whose files are there.
pub fn read_level_by_path(path: &Path) -> Option<Located> {
    read_library().read_by_path(path).map(to_located)
}

/// Ignores case, as does [`read_level_by_hash`].
pub fn read_level_by_id(id: &str) -> Option<Located> {
    read_library().read_by_id(id).map(to_located)
}

pub fn read_level_by_hash(hash: &str) -> Option<Located> {
    read_library().read_by_hash(hash).map(to_located)
}

/// Forgets every level, without deleting any files.
pub fn delete_levels_from_memory() {
    *write_library() = Library::default();
}
