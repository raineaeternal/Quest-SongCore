//! Finding the levels on disk, loading them and telling C++ and the mods.

use std::collections::BTreeMap;
use std::iter;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread;
use std::time::Instant;

use log::{info, warn};
use quest_hook::libil2cpp::SafePtr;
use quest_hook::libil2cpp::thread::{attached_invoke, spawn_attached};
use song_load_rs::library::{Skipped, find_levels};
use song_load_rs::refresh::{Refresh, RefreshQueue};

use super::completion::{Completion, Done};
use super::events::{SONGS_LOADED, SONGS_WILL_REFRESH};
use super::host::{self, Host};
use super::library::{all, read_library, write_library};
use super::{Level, Loaded, Located};
use crate::bridge::{
    CSong, sc_song_loaded, sc_songs_found, sc_songs_loaded, sc_songs_will_refresh,
};
use crate::config::CONFIG;
use crate::loader::{self, Loader};
use crate::main_thread;

const MAX_THREADS: usize = 8;

static REFRESHES: Mutex<RefreshQueue<Host, Done>> = Mutex::new(RefreshQueue::new());

fn refreshes() -> MutexGuard<'static, RefreshQueue<Host, Done>> {
    REFRESHES.lock().expect("the queue lock is never poisoned")
}

/// Whether a refresh is running or queued, whichever language started it.
pub fn are_songs_refreshing() -> bool {
    refreshes().running()
}

/// Loads new levels in the background, or all of them again if `full`. While a
/// refresh is running, this queues another.
pub fn refresh(host: Host, full: bool, done: Done) {
    host::remember(host.clone());
    let refresh = refreshes().request(full, host, done);
    if let Some(refresh) = refresh {
        spawn_attached(move || run(refresh));
    }
}

/// [`refresh`] on the last `RuntimeSongLoader`.
pub fn refresh_remembered(full: bool) -> Completion {
    Completion::of("refresh songs", |host, done| refresh(host, full, done))
}

fn run(first: Refresh<Host, Done>) {
    let mut next = Some(first);
    while let Some(refresh) = next {
        refresh_now(&refresh.target, refresh.full);
        next = refreshes().finish();
        for done in refresh.done {
            done();
        }
    }
}

fn refresh_now(host: &Host, full: bool) {
    let owner = host.owner.as_gc();
    // The C ABI events, then the C++'s own and its bookkeeping, both before
    // the step runs, as the C++'s single event list did.
    main_thread::run_and_wait(|| SONGS_WILL_REFRESH.invoke(&()));
    // SAFETY: `host` keeps the owner alive, here and below.
    unsafe { sc_songs_will_refresh(owner) };

    let started = Instant::now();
    let found = find_all();
    let total = found.len();
    info!("Found {total} levels in {:?}", started.elapsed());
    let mut paths = found.clone();
    if !full {
        let library = read_library();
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
        let mut library = write_library();
        if full {
            *library = loaded.into_iter().collect();
        } else {
            library.extend(loaded);
        }
    }
    loader::save_cache(&|path| found.contains_key(path));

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
fn load_all(host: &Host, paths: BTreeMap<PathBuf, bool>) -> Vec<Located> {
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

fn load(loader: &Loader, path: &Path, wip: bool) -> Option<Level> {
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
fn publish(host: &Host) {
    // Not locked during the calls, because event handlers look levels up.
    let levels = all();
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
