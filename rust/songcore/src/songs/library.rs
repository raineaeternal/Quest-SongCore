//! The loaded levels, and looking them up.

use std::path::Path;
use std::sync::{Arc, LazyLock, RwLock};

use anyhow::Result;
use song_load_rs::cache::FileCache;
use song_load_rs::load;
use song_load_rs::loader::SongLoader;

use super::{Level, LevelObject, Located};
use crate::config::CONFIG;
use crate::loader::Loader;

const CACHE_FILE: &str =
    "/sdcard/ModData/com.beatgames.beatsaber/Mods/SongCore/CachedSongData.json";

pub(super) static SONGS: LazyLock<SongLoader<LevelObject>> =
    LazyLock::new(|| SongLoader::new(CACHE_FILE));

/// The song info cache.
pub fn cache() -> &'static RwLock<FileCache> {
    SONGS.cache()
}

/// Loads one level, a folder or a zip, without adding it to the loaded ones.
/// Blocks.
pub fn load(loader: &Loader, path: &Path, wip: bool) -> Result<Level> {
    let unpack_folder = CONFIG
        .read()
        .expect("the config lock is never poisoned")
        .unpack_folder();
    Ok(load::load(loader, cache(), &unpack_folder, path, wip)?.map(Arc::new))
}

/// The loaded levels, with those that are not WIP first.
pub fn all() -> Vec<Located> {
    SONGS.all()
}

/// The level loaded from `path`, or whose files are there.
pub fn by_path(path: &Path) -> Option<Located> {
    SONGS.by_path(path)
}

/// Ignores case, as does [`by_hash`].
pub fn by_id(id: &str) -> Option<Located> {
    SONGS.by_id(id)
}

pub fn by_hash(hash: &str) -> Option<Located> {
    SONGS.by_hash(hash)
}

/// Forgets every level, without deleting any files.
pub fn clear() {
    SONGS.clear();
}
