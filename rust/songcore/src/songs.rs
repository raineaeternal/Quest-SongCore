//! The loaded levels: refreshing, deleting and finding them. Rust code calls
//! these directly. C++ mods use `API::Loading` in `shared/SongCore.hpp`.
//!
//! [`LIBRARY`] is the only list that counts. `RuntimeSongLoader` in C++ runs the
//! events and has copies for old mods, which changing does nothing here.

use std::collections::BTreeMap;
use std::fs;
use std::io::{self, ErrorKind};
use std::iter;
use std::path::{Path, PathBuf};
use std::sync::{LazyLock, Mutex, RwLock};
use std::thread;
use std::time::Instant;

use log::{info, warn};
use quest_hook::libil2cpp::thread::{attached_invoke, spawn_attached};
use quest_hook::libil2cpp::{Il2CppObject, SafePtr};
use song_load_rs::library::{self, Skipped, find_levels};
use song_load_rs::refresh::{Refresh, RefreshQueue};

use crate::bridge::{
    CSong, sc_song_deleted, sc_song_loaded, sc_song_will_be_deleted, sc_songs_found,
    sc_songs_loaded, sc_songs_will_refresh,
};
use crate::config::CONFIG;
use crate::loader::{self, Loader};

const MAX_THREADS: usize = 8;

/// A `CustomBeatmapLevel`. The GC does not see Rust's heap, so keep levels only
/// in a `SafePtr`.
pub type LevelObject = SafePtr<Il2CppObject>;
pub type Level = library::Level<LevelObject>;

/// Runs when the work is done, on the thread that did it.
pub type Done = Box<dyn FnOnce() + Send>;

/// The running game's `RuntimeSongLoader`, which a soft restart replaces.
pub struct Host {
    pub owner: SafePtr<Il2CppObject>,
    /// Its objects belong to `owner`, which keeps them alive.
    pub loader: Loader,
}

static LIBRARY: LazyLock<RwLock<library::Library<LevelObject>>> = LazyLock::new(RwLock::default);
static REFRESHES: Mutex<RefreshQueue<Host, Done>> = Mutex::new(RefreshQueue::new());

/// Loads new levels in the background, or all of them again if `full`. While a
/// refresh is running, this queues another.
pub fn refresh(host: Host, full: bool, done: Done) {
    let refresh = REFRESHES
        .lock()
        .expect("the queue lock is never poisoned")
        .request(full, host, done);
    if let Some(refresh) = refresh {
        spawn_attached(move || run(refresh));
    }
}

/// Deletes a level and its files in the background. `path` is where it was
/// loaded from, or its folder.
pub fn delete(owner: SafePtr<Il2CppObject>, path: PathBuf, done: Done) {
    spawn_attached(move || {
        delete_now(&owner, &path);
        done();
    });
}

/// Forgets every level, without deleting any files.
pub fn clear() {
    *LIBRARY.write().expect("the library lock is never poisoned") = library::Library::default();
}

/// The loaded levels, with those that are not WIP first.
pub fn all() -> Vec<Level> {
    let library = LIBRARY.read().expect("the library lock is never poisoned");
    library.iter().map(|(_, level)| level.clone()).collect()
}

/// The level loaded from `path`, or whose files are there.
pub fn by_path(path: &Path) -> Option<Level> {
    let library = LIBRARY.read().expect("the library lock is never poisoned");
    library.by_path(path).map(|(_, level)| level.clone())
}

/// Ignores case, as does [`by_hash`].
pub fn by_id(id: &str) -> Option<Level> {
    let library = LIBRARY.read().expect("the library lock is never poisoned");
    library.by_id(id).cloned()
}

pub fn by_hash(hash: &str) -> Option<Level> {
    let library = LIBRARY.read().expect("the library lock is never poisoned");
    library.by_hash(hash).cloned()
}

fn run(first: Refresh<Host, Done>) {
    let mut next = Some(first);
    while let Some(refresh) = next {
        refresh_now(&refresh.target, refresh.full);
        next = REFRESHES
            .lock()
            .expect("the queue lock is never poisoned")
            .finish();
        for done in refresh.done {
            done();
        }
    }
}

fn refresh_now(host: &Host, full: bool) {
    let owner = host.owner.as_weak();
    // SAFETY: `host` keeps the owner alive, here and below.
    unsafe { sc_songs_will_refresh(owner) };

    let started = Instant::now();
    let mut paths = find_all();
    let total = paths.len();
    if !full {
        let library = LIBRARY.read().expect("the library lock is never poisoned");
        paths.retain(|path, _| !library.contains(path));
    }
    unsafe { sc_songs_found(owner, total - paths.len(), total) };

    let loaded = load_all(host, paths);
    info!(
        "Loaded {} new levels of {total} in {:?}",
        loaded.len(),
        started.elapsed()
    );
    {
        // The old levels stay available until here.
        let mut library = LIBRARY.write().expect("the library lock is never poisoned");
        if full {
            *library = loaded.into_iter().collect();
        } else {
            library.extend(loaded);
        }
    }
    loader::save_cache();

    publish(host);
    info!("Refreshed in {:?}", started.elapsed());
}

/// Every level in the configured folders, and whether it is WIP.
fn find_all() -> BTreeMap<PathBuf, bool> {
    let roots: Vec<(PathBuf, bool)> = {
        let config = CONFIG.read().expect("the config lock is never poisoned");
        [false, true]
            .into_iter()
            .flat_map(|wip| {
                config
                    .level_paths(wip)
                    .iter()
                    .map(move |path| (path.clone(), wip))
            })
            .collect()
    };

    let mut levels = BTreeMap::new();
    for (root, wip) in roots {
        let found = find_levels(&root, &mut |path, reason| {
            let reason = match reason {
                Skipped::NoInfo => "it has no info.dat".to_owned(),
                Skipped::Unreadable(error) => error.to_string(),
            };
            warn!("Skipping {}: {reason}", path.display());
        });
        match found {
            Ok(found) => {
                for path in found {
                    levels.entry(path).or_insert(wip);
                }
            }
            Err(error) => warn!("Cannot load songs from {}: {error}", root.display()),
        }
    }
    levels
}

/// Loads levels on several threads. Those that fail are logged and left out.
fn load_all(host: &Host, paths: BTreeMap<PathBuf, bool>) -> Vec<(PathBuf, Level)> {
    let threads = paths.len().min(MAX_THREADS);
    let queue = Mutex::new(paths.into_iter());
    let work = || {
        iter::from_fn(|| {
            queue
                .lock()
                .expect("the level queue lock is never poisoned")
                .next()
        })
        .filter_map(|(path, wip)| {
            let level = load(&host.loader, &path, wip);
            // SAFETY: `host` keeps the owner alive.
            unsafe { sc_song_loaded(host.owner.as_weak()) };
            Some((path, level?))
        })
        .collect::<Vec<_>>()
    };
    thread::scope(|scope| {
        let workers: Vec<_> = (0..threads)
            // SAFETY: the guard is the thread's only one.
            .map(|_| scope.spawn(|| unsafe { attached_invoke(work) }))
            .collect();
        workers
            .into_iter()
            .flat_map(|worker| worker.join().expect("loading does not panic"))
            .collect()
    })
}

fn load(loader: &Loader, path: &Path, wip: bool) -> Option<Level> {
    match loader.load(path, wip) {
        Ok(level) => Some(Level {
            id: level.id,
            folder: level.folder,
            wip,
            object: SafePtr::new(level.object),
        }),
        Err(error) => {
            warn!("Cannot load {}: {error:#}", path.display());
            None
        }
    }
}

/// Gives C++ the levels, for the level packs, its copies and the events.
fn publish(host: &Host) {
    // Not locked during the call, because event handlers look levels up.
    let levels: Vec<(PathBuf, Level)> = {
        let library = LIBRARY.read().expect("the library lock is never poisoned");
        library
            .iter()
            .map(|(path, level)| (path.to_owned(), level.clone()))
            .collect()
    };
    let songs: Vec<_> = levels
        .iter()
        .map(|(path, level)| CSong::new(path, level.wip, level.object.as_weak()))
        .collect();
    // SAFETY: `host` and `levels` keep everything alive.
    unsafe { sc_songs_loaded(host.owner.as_weak(), songs.as_ptr(), songs.len()) };
}

fn delete_now(owner: &SafePtr<Il2CppObject>, path: &Path) {
    let found = {
        let library = LIBRARY.read().expect("the library lock is never poisoned");
        library
            .by_path(path)
            .map(|(path, level)| (path.to_owned(), level.clone()))
    };
    let Some((path, level)) = found else {
        warn!(
            "Cannot delete {}, no level was loaded from it",
            path.display()
        );
        return;
    };
    info!("Deleting {}", path.display());

    let song = CSong::new(&path, level.wip, level.object.as_weak());
    // SAFETY: `owner`, `path` and `level` outlive both calls.
    unsafe { sc_song_will_be_deleted(owner.as_weak(), &song) };
    for path in [&path, &level.folder] {
        if let Err(error) = remove(path) {
            warn!("Cannot delete {}: {error}", path.display());
        }
    }
    LIBRARY
        .write()
        .expect("the library lock is never poisoned")
        .remove(&path);
    unsafe { sc_song_deleted(owner.as_weak(), &song) };
}

/// Deletes a file or folder, if it exists.
fn remove(path: &Path) -> io::Result<()> {
    let removed = fs::symlink_metadata(path).and_then(|metadata| {
        if metadata.is_dir() {
            fs::remove_dir_all(path)
        } else {
            fs::remove_file(path)
        }
    });
    match removed {
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(()),
        removed => removed,
    }
}
