//! Finding the levels on disk, loading them and telling C++ and the mods.

use std::collections::{BTreeMap, BTreeSet};
use std::iter;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread;
use std::time::Instant;

use log::{info, warn};
use quest_hook::libil2cpp::SafePtr;
use quest_hook::libil2cpp::thread::{attached_invoke, spawn_attached};
use song_load_rs::library::{
    Root, Skipped, read_level_paths_in_folder, read_level_paths_in_root, resolve_in_roots,
};
use song_load_rs::refresh::{Refresh, RefreshQueue, Scope, Search};

use super::completion::{Completion, Done};
use super::events::{SONGS_LOADED, SONGS_WILL_REFRESH};
use super::host::{Host, update_last_host};
use super::library::{read_levels, read_library, write_library};
use super::{Level, Loaded, Located};
use crate::bridge::{
    CSong, sc_song_loaded, sc_songs_found, sc_songs_loaded, sc_songs_will_refresh,
};
use crate::config::CONFIG;
use crate::loader::{self, Loader};
use crate::main_thread;

const MAX_THREADS: usize = 8;

/// Where levels are, and whether each is WIP.
type Levels = BTreeMap<PathBuf, bool>;

static REFRESHES: Mutex<RefreshQueue<Host, Done>> = Mutex::new(RefreshQueue::new());

fn lock_refresh_queue() -> MutexGuard<'static, RefreshQueue<Host, Done>> {
    REFRESHES.lock().expect("the queue lock is never poisoned")
}

/// Whether a refresh is running or queued, whichever language started it.
pub fn are_songs_refreshing() -> bool {
    lock_refresh_queue().is_running()
}

/// Brings the levels in `scope` up to date in the background. While a refresh
/// is running, this queues another.
pub fn update_levels(host: Host, scope: Scope, done: Done) {
    update_last_host(host.clone());
    let refresh = lock_refresh_queue().create_refresh(scope, host, done);
    if let Some(refresh) = refresh {
        spawn_attached(move || update_levels_from_queue(refresh));
    }
}

/// [`update_levels`] on the last `RuntimeSongLoader`.
pub fn update_levels_on_last_host(scope: Scope) -> Completion {
    Completion::of("refresh songs", |host, done| {
        update_levels(host, scope, done)
    })
}

/// Runs `first`, then every refresh that was queued meanwhile.
fn update_levels_from_queue(first: Refresh<Host, Done>) {
    let mut next = Some(first);
    while let Some(refresh) = next {
        update_levels_in_scope(&refresh.target, &refresh.scope);
        next = lock_refresh_queue().update_to_next();
        for done in refresh.done {
            done();
        }
    }
}

fn update_levels_in_scope(host: &Host, scope: &Scope) {
    let owner = host.owner.as_gc();
    // The C ABI events, then the C++'s own and its bookkeeping, both before
    // the step runs, as the C++'s single event list did.
    main_thread::run_and_wait(|| SONGS_WILL_REFRESH.invoke(&()));
    // SAFETY: `host` keeps the owner alive, here and below.
    unsafe { sc_songs_will_refresh(owner) };

    let started = Instant::now();
    let roots = read_level_roots();
    let mut found = Levels::new();
    if scope.search != Search::Nothing {
        for (root, wip) in &roots {
            read_level_paths(root, *wip, &roots, &mut found);
        }
    }
    let mut requested_folders = BTreeSet::new();
    for path in &scope.paths {
        let Some((folder, wip)) = resolve_in_roots(&roots, path) else {
            warn!("{} is in none of the level folders", path.display());
            continue;
        };
        if scope.search != Search::Nothing || read_level_paths(&folder, wip, &roots, &mut found) {
            requested_folders.insert(folder);
        }
    }
    info!("Found {} levels in {:?}", found.len(), started.elapsed());

    let is_outdated = |path: &Path| {
        scope.search == Search::All
            || path
                .ancestors()
                .any(|folder| requested_folders.contains(folder))
    };
    let mut paths = found.clone();
    let kept = {
        let library = read_library();
        paths.retain(|path, _| is_outdated(path) || !library.contains(path));
        match scope.search {
            Search::Nothing => library
                .iter()
                .filter(|(path, _)| !is_outdated(path))
                .count(),
            Search::New | Search::All => found.len() - paths.len(),
        }
    };
    unsafe { sc_songs_found(owner, kept, kept + paths.len()) };

    let loaded = create_levels(host, paths);
    info!(
        "Loaded {} levels and kept {kept} in {:?}",
        loaded.len(),
        started.elapsed()
    );
    // The old levels stay available until here.
    write_library().update_levels(is_outdated, loaded);
    // Without a search, the levels that were kept were not seen just now, but
    // checking each of them would take as long as one.
    loader::save_cache(&|path| {
        found.contains_key(path)
            || scope.search == Search::Nothing && read_library().contains(path)
    });

    update_cpp_levels(host);
    info!("Refreshed in {:?}", started.elapsed());
}

/// The configured level folders.
fn read_level_roots() -> Vec<Root> {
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
}

/// Adds the levels in `folder` to `levels`, and `folder` itself if it is one
/// and not a root. Returns false if it cannot be searched.
fn read_level_paths(folder: &Path, wip: bool, roots: &[Root], levels: &mut Levels) -> bool {
    let mut skipped = |path: &Path, reason| {
        let reason = match reason {
            Skipped::NoInfo => "it has no info.dat".to_owned(),
            Skipped::Unreadable(error) => error.to_string(),
        };
        warn!("Skipping {}: {reason}", path.display());
    };
    let found = if roots.iter().any(|(root, _)| root == folder) {
        read_level_paths_in_root(folder, &mut skipped)
    } else {
        read_level_paths_in_folder(folder, &mut skipped)
    };
    match found {
        Ok(found) => {
            for path in found {
                levels.entry(path).or_insert(wip);
            }
            true
        }
        Err(error) => {
            warn!("Cannot load songs from {}: {error}", folder.display());
            false
        }
    }
}

/// Loads levels on several threads. Those that fail are logged and left out.
fn create_levels(host: &Host, paths: Levels) -> Vec<Located> {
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
            let level = create_level(&host.loader, &path, wip);
            // SAFETY: `host` keeps the owner alive.
            unsafe { sc_song_loaded(host.owner.as_gc()) };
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

fn create_level(loader:&Loader, path: &Path, wip: bool) -> Option<Level> {
    match loader.load(path, wip) {
        Ok(level) => Some(Level {
            id: level.id,
            folder: level.folder,
            wip,
            object: Arc::new(Loaded {
                object: SafePtr::new(level.object),
                info: level.info.text,
                version: level.info.version,
                details: level.info.details,
            }),
        }),
        Err(error) => {
            warn!("Cannot load {}: {error:#}", path.display());
            None
        }
    }
}

/// Gives C++ the levels, for the level packs, its copies and the events.
fn update_cpp_levels(host: &Host) {
    // Not locked during the calls, because event handlers look levels up.
    let levels = read_levels();
    let sent = levels.clone();
    main_thread::run_and_wait(move || SONGS_LOADED.invoke(&sent));
    let songs: Vec<_> = levels
        .iter()
        .map(|(path, level)| CSong::new(path, level.wip, level.object.object.as_gc()))
        .collect();
    let owner = host.owner.as_gc();
    // SAFETY: `host` and `levels` keep everything alive.
    unsafe { sc_songs_loaded(owner, songs.as_ptr(), songs.len()) };
}
