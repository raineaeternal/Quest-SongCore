//! The loaded levels: refreshing, deleting and finding them. Rust code calls
//! these directly. Mods call the C ABI in `api`, which runs these events.
//!
//! [`LIBRARY`] is the only list that counts. `RuntimeSongLoader` in C++ runs
//! the game-visible events and has the level packs, which changing does
//! nothing here.

use std::collections::BTreeMap;
use std::fs;
use std::io::{self, ErrorKind};
use std::iter;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, LazyLock, Mutex, RwLock};
use std::thread;
use std::time::Instant;

use bs_cordl::GlobalNamespace::{BeatmapLevel, BeatmapLevelsRepository};
use log::{info, warn};
use quest_hook::libil2cpp::thread::{attached_invoke, spawn_attached};
use quest_hook::libil2cpp::{Gc, Il2CppObject, SafePtr, unsafe_impl_reference_type};
use song_load_rs::details::{DifficultyDetails, LevelDetails, SaveDataVersion};
use song_load_rs::library::{self, Skipped, find_levels};
use song_load_rs::refresh::{Refresh, RefreshQueue};

use crate::bridge::{
    CSong, sc_song_deleted, sc_song_loaded, sc_song_will_be_deleted, sc_songs_found,
    sc_songs_loaded, sc_songs_will_refresh,
};
use crate::config::CONFIG;
use crate::event::Event;
use crate::loader::{self, Loader};
use crate::main_thread;

const MAX_THREADS: usize = 8;

/// The game object of a loaded level, and what the C ABI reads from it. The
/// GC does not see Rust's heap, so keep objects only in a `SafePtr`.
pub struct Loaded {
    /// A `CustomBeatmapLevel`.
    pub object: SafePtr<BeatmapLevel>,
    /// The text of the level's `Info.dat`.
    pub info: Arc<str>,
    pub version: SaveDataVersion,
    /// The custom data of the `Info.dat`, if it parsed.
    pub details: Option<LevelDetails>,
}

pub type LevelObject = Arc<Loaded>;
pub type Level = library::Level<LevelObject>;

/// The hash in a level's ID, empty for a level without one.
pub fn hash(level: &Level) -> &str {
    library::hash_from_level_id(&level.id)
}

/// The `Info.dat` custom data for one characteristic and difficulty.
pub fn difficulty_details<'a>(
    level: &'a Level,
    characteristic_name: &str,
    difficulty: i32,
) -> Option<&'a DifficultyDetails> {
    level
        .object
        .details
        .as_ref()?
        .difficulty(characteristic_name, difficulty)
}

/// The C++ `CustomBeatmapLevelsRepository`, passed to the pack events as the
/// C++ API passed its own copies. Only C++ runs the refresh, so only C++
/// supplies it.
#[derive(Clone, Copy)]
pub struct Repository(pub Gc<BeatmapLevelsRepository>);

/// Runs when the work is done, on the thread that did it.
pub type Done = Box<dyn FnOnce() + Send>;

/// A refresh or deletion that a C ABI caller can wait for.
#[derive(Clone, Default)]
pub struct Completion(Arc<(Mutex<bool>, Condvar)>);

impl Completion {
    fn finish(&self) {
        *self.0.0.lock().expect("the completion lock is never poisoned") = true;
        self.0.1.notify_all();
    }

    pub fn is_done(&self) -> bool {
        *self.0.0.lock().expect("the completion lock is never poisoned")
    }

    pub fn wait(&self) {
        let mut done = self.0.0.lock().expect("the completion lock is never poisoned");
        while !*done {
            done = self.0.1.wait(done).expect("the completion lock is never poisoned");
        }
    }

    pub fn done() -> Self {
        let completion = Self::default();
        completion.finish();
        completion
    }
}

pub static SONGS_WILL_REFRESH: Event<()> = Event::new();
pub static SONGS_LOADED: Event<Vec<(PathBuf, Level)>> = Event::new();
pub static CUSTOM_LEVEL_PACKS_WILL_REFRESH: Event<Repository> = Event::new();
pub static CUSTOM_LEVEL_PACKS_REFRESHED: Event<Repository> = Event::new();
pub static SONG_WILL_BE_DELETED: Event<(PathBuf, Level)> = Event::new();
pub static SONG_DELETED: Event<()> = Event::new();

/// Whether the most recent refresh has yet to publish. What
/// `songcore_are_songs_refreshing` reads, since a refresh may start in C++.
static REFRESHING: AtomicBool = AtomicBool::new(false);

pub fn are_songs_refreshing() -> bool {
    REFRESHING.load(Ordering::Relaxed)
}

/// Runs when the work is done, on the thread that did it.
///
/// The C++ `SongCore.SongLoader.RuntimeSongLoader`. Rust never reads it;
/// an owner is only ever handed back to C++, and bs_cordl has nothing to say
/// about a class the mod itself makes.
#[repr(C)]
pub struct RuntimeSongLoader {
    object: Il2CppObject,
}
unsafe_impl_reference_type!(in quest_hook::libil2cpp for RuntimeSongLoader.object =>
    SongCore.SongLoader.RuntimeSongLoader);

/// The running game's `RuntimeSongLoader`, which a soft restart replaces.
pub struct Host {
    pub owner: SafePtr<RuntimeSongLoader>,
    /// Its objects belong to `owner`, which keeps them alive.
    pub loader: Loader,
}

impl Clone for Host {
    fn clone(&self) -> Self {
        Host {
            owner: self.owner.clone(),
            loader: self.loader,
        }
    }
}

static LIBRARY: LazyLock<RwLock<library::Library<LevelObject>>> = LazyLock::new(RwLock::default);
static REFRESHES: Mutex<RefreshQueue<Host, Done>> = Mutex::new(RefreshQueue::new());
/// The last `RuntimeSongLoader` to ask for anything, for calls that have no
/// owner of their own, like the C ABI and the Refresh button's C++ class.
static HOST: RwLock<Option<Host>> = RwLock::new(None);

/// Remembers `host` as the one to use when a call has no owner.
pub fn host(host: Host) {
    *HOST.write().expect("the host lock is never poisoned") = Some(host);
}

/// Loads new levels in the background, or all of them again if `full`. While a
/// refresh is running, this queues another.
pub fn refresh(host: Host, full: bool, done: Done) {
    crate::songs::host(host.clone());
    REFRESHING.store(true, Ordering::Relaxed);
    let done = move || {
        REFRESHING.store(are_songs_refreshing_again(), Ordering::Relaxed);
        done();
    };
    let refresh = REFRESHES
        .lock()
        .expect("the queue lock is never poisoned")
        .request(full, host, Box::new(done));
    if let Some(refresh) = refresh {
        spawn_attached(move || run(refresh));
    }
}

/// Whether a refresh is still queued behind the one finishing.
fn are_songs_refreshing_again() -> bool {
    REFRESHES
        .lock()
        .expect("the queue lock is never poisoned")
        .running()
}

/// Refreshes the remembered `RuntimeSongLoader`'s levels.
pub fn refresh_remembered(full: bool) -> Completion {
    let Some(host) = HOST.read().expect("the host lock is never poisoned").clone() else {
        warn!("Cannot refresh songs, no song loader has started yet");
        return Completion::done();
    };
    let completion = Completion::default();
    let done = completion.clone();
    refresh(
        host,
        full,
        Box::new(move || done.finish()),
    );
    completion
}

/// Deletes a level and its files in the background. `path` is where it was
/// loaded from, or its folder.
pub fn delete(owner: SafePtr<RuntimeSongLoader>, path: PathBuf, done: Done) {
    spawn_attached(move || {
        delete_now(&owner, &path);
        done();
    });
}

/// [`delete`] on the remembered `RuntimeSongLoader`.
pub fn delete_remembered(path: PathBuf) -> Completion {
    let Some(owner) = HOST
        .read()
        .expect("the host lock is never poisoned")
        .as_ref()
        .map(|host| host.owner.clone())
    else {
        warn!("Cannot delete a song, no song loader has started yet");
        return Completion::done();
    };
    let completion = Completion::default();
    let done = completion.clone();
    delete(
        owner,
        path,
        Box::new(move || done.finish()),
    );
    completion
}

/// Forgets every level, without deleting any files.
pub fn clear() {
    *LIBRARY.write().expect("the library lock is never poisoned") = library::Library::default();
}

/// The loaded levels, with those that are not WIP first.
pub fn all() -> Vec<Level> {
    located_all().into_iter().map(|(_, level)| level).collect()
}

/// As [`all`], with the paths the levels were loaded from.
fn located_all() -> Vec<(PathBuf, Level)> {
    let library = LIBRARY.read().expect("the library lock is never poisoned");
    let mut levels: Vec<(PathBuf, Level)> = library
        .iter()
        .map(|(path, level)| (path.to_owned(), level.clone()))
        .collect();
    levels.sort_by_key(|(_, level)| level.wip);
    levels
}

/// The level loaded from `path`, or whose files are there.
pub fn by_path(path: &Path) -> Option<Level> {
    let library = LIBRARY.read().expect("the library lock is never poisoned");
    library.by_path(path).map(|(_, level)| level.clone())
}

/// The loaded levels with the paths they were loaded from, for the C ABI.
pub fn all_located() -> Vec<(PathBuf, Level)> {
    located_all()
}

/// The level loaded from `path`, or whose files are there, and that path.
pub fn by_path_located(path: &Path) -> Option<(PathBuf, Level)> {
    let library = LIBRARY.read().expect("the library lock is never poisoned");
    library
        .by_path(path)
        .map(|(loaded, level)| (loaded.to_owned(), level.clone()))
}

/// As [`by_id`], with the path the level was loaded from.
pub fn by_id_located(id: &str) -> Option<(PathBuf, Level)> {
    by_path_located(
        LIBRARY
            .read()
            .expect("the library lock is never poisoned")
            .ids()
            .get(&id.to_ascii_lowercase())?,
    )
}

/// As [`by_hash`], with the path the level was loaded from.
pub fn by_hash_located(hash: &str) -> Option<(PathBuf, Level)> {
    by_path_located(
        LIBRARY
            .read()
            .expect("the library lock is never poisoned")
            .hashes()
            .get(&hash.to_ascii_lowercase())?,
    )
}

/// The `RuntimeSongLoader` of the last host, for the queries that C++
/// answers, like the load progress.
pub fn owner() -> Option<Gc<RuntimeSongLoader>> {
    HOST.read()
        .expect("the host lock is never poisoned")
        .as_ref()
        .map(|host| host.owner.as_weak())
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

/// The first level `predicate` accepts, with the path it was loaded from.
pub fn by_function(predicate: impl Fn(&Level) -> bool) -> Option<(PathBuf, Level)> {
    let library = LIBRARY.read().expect("the library lock is never poisoned");
    library
        .iter()
        .find(|(_, level)| predicate(level))
        .map(|(path, level)| (path.to_owned(), level.clone()))
}

/// `RuntimeSongLoader::RefreshLevelPacks`, for the C ABI.
pub fn refresh_level_packs() {
    let Some(owner) = HOST
        .read()
        .expect("the host lock is never poisoned")
        .as_ref()
        .map(|host| host.owner.as_weak())
    else {
        return;
    };
    // SAFETY: `HOST` keeps the loader alive through the call.
    unsafe { crate::bridge::sc_refresh_level_packs(owner) };
}

/// What `RuntimeSongLoader::RefreshLevelPacks` reports at its two steps, on
/// the main thread, as the C++ ran them.
pub fn packs_will_refresh(repository: Repository) {
    main_thread::run_and_wait(move || CUSTOM_LEVEL_PACKS_WILL_REFRESH.invoke(&repository));
}

pub fn packs_refreshed(repository: Repository) {
    main_thread::run_and_wait(move || CUSTOM_LEVEL_PACKS_REFRESHED.invoke(&repository));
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
    // The C ABI events, then the C++'s own and its bookkeeping, both before
    // the step runs, as the C++'s single event list did.
    main_thread::run_and_wait(|| SONGS_WILL_REFRESH.invoke(&()));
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
            object: Arc::new(Loaded {
                object: SafePtr::new(level.object.as_gc()),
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
    let levels = located_all();
    let sent = levels.clone();
    main_thread::run_and_wait(move || SONGS_LOADED.invoke(&sent));
    let songs: Vec<_> = levels
        .iter()
        .map(|(path, level)| CSong::new(path, level.wip, level.object.object.as_weak()))
        .collect();
    let owner = host.owner.as_weak();
    // SAFETY: `host` and `levels` keep everything alive.
    unsafe { sc_songs_loaded(owner, songs.as_ptr(), songs.len()) };
}

fn delete_now(owner: &SafePtr<RuntimeSongLoader>, path: &Path) {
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

    let deleted = (path.clone(), level.clone());
    main_thread::run_and_wait(move || SONG_WILL_BE_DELETED.invoke(&deleted));
    let song = CSong::new(&path, level.wip, level.object.object.as_weak());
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
    // As in the C++, deleted levels stay findable until the next refresh.
    unsafe { sc_song_deleted(owner.as_weak(), &song) };
    main_thread::run_and_wait(|| SONG_DELETED.invoke(&()));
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
