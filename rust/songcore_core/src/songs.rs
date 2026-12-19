//! The loaded levels: refreshing, deleting and finding them. Rust code calls
//! these directly. Other mods use the C ABI in `songcore::api`.
//!
//! [`LIBRARY`] is the only list that counts.

use std::collections::BTreeMap;
use std::fs;
use std::io::{self, ErrorKind};
use std::iter;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, LazyLock, Mutex, RwLock};
use std::thread;
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use bs_cordl::GlobalNamespace::{BeatmapLevel, BeatmapLevelPack, BeatmapLevelsModel, BeatmapLevelsRepository};
use bs_cordl::UnityEngine::Sprite;
use log::{error, info, warn};
use quest_hook::libil2cpp::thread::{attached_invoke, spawn_attached};
use quest_hook::libil2cpp::{Gc, SafePtr};
use song_load_rs::library::{self, Skipped, find_levels};
use song_load_rs::refresh::{Refresh, RefreshQueue};
use songcore_il2cpp::main_thread;

use crate::event::Event;
use crate::loader::{CustomLevel, Loader};
use crate::repository::{self, Repository};
use crate::{assets, state};

const MAX_THREADS: usize = 8;

/// The GC does not see Rust's heap, so a level keeps its objects only in a
/// `SafePtr`.
pub type Level = Arc<CustomLevel>;
type Entry = library::Level<Level>;

/// Runs when the work is done, on the thread that did it.
pub type Done = Box<dyn FnOnce() + Send>;

pub static SONGS_WILL_REFRESH: Event<()> = Event::new();
pub static SONGS_LOADED: Event<Vec<Level>> = Event::new();
pub static CUSTOM_LEVEL_PACKS_WILL_REFRESH: Event<()> = Event::new();
pub static CUSTOM_LEVEL_PACKS_REFRESHED: Event<()> = Event::new();
pub static SONG_WILL_BE_DELETED: Event<Level> = Event::new();
pub static SONG_DELETED: Event<()> = Event::new();

/// The running game's objects, which a soft restart replaces.
pub struct Host {
    loader: Loader,
    levels_model: SafePtr<BeatmapLevelsModel>,
    custom_pack: SafePtr<BeatmapLevelPack>,
    wip_pack: SafePtr<BeatmapLevelPack>,
    repository: Mutex<Repository>,
}

impl Host {
    pub fn custom_pack(&self) -> Gc<BeatmapLevelPack> {
        self.custom_pack.as_weak()
    }

    pub fn wip_pack(&self) -> Gc<BeatmapLevelPack> {
        self.wip_pack.as_weak()
    }

    pub fn repository(&self) -> Gc<BeatmapLevelsRepository> {
        self.repository
            .lock()
            .expect("the repository lock is never poisoned")
            .object
            .as_weak()
    }
}

static HOST: RwLock<Option<Arc<Host>>> = RwLock::new(None);
static LIBRARY: LazyLock<RwLock<library::Library<Level>>> = LazyLock::new(RwLock::default);
static REFRESHES: Mutex<RefreshQueue<Arc<Host>, Done>> = Mutex::new(RefreshQueue::new());
/// The game's `_allLoadedBeatmapLevelsRepository`, with its pack list.
static ALL_LOADED: Mutex<Option<Repository>> = Mutex::new(None);

static LOADED: AtomicBool = AtomicBool::new(false);
static LOADED_SONGS: AtomicUsize = AtomicUsize::new(0);
static TOTAL_SONGS: AtomicUsize = AtomicUsize::new(0);

/// Work that can be waited for.
#[derive(Clone, Default)]
pub struct Completion(Arc<(Mutex<bool>, Condvar)>);

impl Completion {
    fn finish(&self) {
        *self.0.0.lock().expect("the completion lock is never poisoned") = true;
        self.0.1.notify_all();
    }

    /// Finishes this completion.
    pub fn done(&self) -> Done {
        let completion = self.clone();
        Box::new(move || completion.finish())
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
}

pub fn instance() -> Option<Arc<Host>> {
    HOST.read().expect("the host lock is never poisoned").clone()
}

/// The `LoadAllBeatmapLevelPacks` hook: SongCore adds its packs to this.
pub fn set_all_loaded_repository(repository: Gc<BeatmapLevelsRepository>) {
    let mut wrapped = Repository::wrap(repository);
    if let Some(wrapped) = wrapped.as_mut() {
        wrapped.fix_backing_dictionaries();
    }
    *ALL_LOADED.lock().expect("the all loaded lock is never poisoned") = wrapped;
}

fn sprite(bytes: &[u8]) -> Gc<Sprite> {
    Gc::new(songcore_il2cpp::bsml::sprite_load_raw(bytes).0.cast())
}

/// `localtime` says April 1st, or a 1 in 20 chance.
fn evil() -> bool {
    let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default();
    let mut april_first = false;
    let seconds = now.as_secs() as libc::time_t;
    let mut local: libc::tm = unsafe { std::mem::zeroed() };
    // SAFETY: both pointers are valid for the call.
    if !unsafe { libc::localtime_r(&seconds, &mut local) }.is_null() {
        april_first = local.tm_mday == 1 && local.tm_mon == 3;
    }
    april_first || now.subsec_nanos().is_multiple_of(20)
}

/// Creates the custom packs and loads every level. A second call does nothing.
pub fn initialize(loader: Loader, levels_model: Gc<BeatmapLevelsModel>) {
    if instance().is_some() || levels_model.is_null() {
        return;
    }
    let cover = if evil() { assets::CUSTOM_LEVELS_COVER_EVIL } else { assets::CUSTOM_LEVELS_COVER };
    let prefix = crate::CUSTOM_LEVEL_PACK_PREFIX;
    let (Some(custom_pack), Some(wip_pack), Some(repository)) = (
        repository::new_pack(&format!("{prefix}CustomLevels"), "Custom Levels", sprite(cover)),
        repository::new_pack(
            &format!("{prefix}CustomWIPLevels"),
            "Custom WIP Levels",
            sprite(assets::CUSTOM_WIP_LEVELS_COVER),
        ),
        Repository::new(),
    ) else {
        error!("Failed to create the custom level packs");
        return;
    };
    let host = Arc::new(Host {
        loader,
        levels_model: SafePtr::new(levels_model),
        custom_pack,
        wip_pack,
        repository: Mutex::new(repository),
    });
    *HOST.write().expect("the host lock is never poisoned") = Some(host);
    refresh(true, Box::new(|| {}));
}

/// Forgets the game's objects and every level, without deleting any files.
pub fn dispose() {
    HOST.write().expect("the host lock is never poisoned").take();
    clear();
}

/// Loads new levels in the background, or all of them again if `full`. While a
/// refresh is running, this queues another.
pub fn refresh(full: bool, done: Done) {
    let Some(host) = instance() else {
        done();
        return;
    };
    let refresh = REFRESHES
        .lock()
        .expect("the queue lock is never poisoned")
        .request(full, host, done);
    match refresh {
        Some(refresh) => {
            spawn_attached(move || run(refresh));
        }
        None => info!("Queued a refresh for after the running one"),
    }
}

/// Deletes a level and its files in the background. `path` is where it was
/// loaded from, or its folder.
pub fn delete(path: PathBuf, done: Done) {
    spawn_attached(move || {
        delete_now(&path);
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
    library.iter().map(|(_, level)| level.object.clone()).collect()
}

/// The level loaded from `path`, or whose files are there.
pub fn by_path(path: &Path) -> Option<Level> {
    let library = LIBRARY.read().expect("the library lock is never poisoned");
    library.by_path(path).map(|(_, level)| level.object.clone())
}

/// Ignores case, as does [`by_hash`].
pub fn by_id(id: &str) -> Option<Level> {
    let library = LIBRARY.read().expect("the library lock is never poisoned");
    library.by_id(id).map(|level| level.object.clone())
}

pub fn by_hash(hash: &str) -> Option<Level> {
    let library = LIBRARY.read().expect("the library lock is never poisoned");
    library.by_hash(hash).map(|level| level.object.clone())
}

/// The first level `predicate` accepts.
pub fn by_function(predicate: impl Fn(&Level) -> bool) -> Option<Level> {
    let library = LIBRARY.read().expect("the library lock is never poisoned");
    library
        .iter()
        .map(|(_, level)| &level.object)
        .find(|level| predicate(level))
        .cloned()
}

/// The custom level whose `BeatmapLevel` is `level`.
pub fn by_object(level: Gc<BeatmapLevel>) -> Option<Level> {
    let id = level.as_ref()?.levelID.as_ref()?.to_string_lossy();
    let found = by_id(&id)?;
    (found.level() == level).then_some(found)
}

pub fn are_songs_loaded() -> bool {
    LOADED.load(Ordering::Acquire)
}

pub fn are_songs_refreshing() -> bool {
    REFRESHES.lock().expect("the queue lock is never poisoned").running()
}

/// Loaded and total level counts of the current refresh.
pub fn load_counts() -> (usize, usize) {
    (LOADED_SONGS.load(Ordering::Relaxed), TOTAL_SONGS.load(Ordering::Relaxed))
}

pub fn load_progress() -> f32 {
    let (loaded, total) = load_counts();
    loaded as f32 / total as f32
}

fn run(first: Refresh<Arc<Host>, Done>) {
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
    main_thread::run_and_wait(|| SONGS_WILL_REFRESH.invoke(&()));
    LOADED.store(false, Ordering::Release);

    let started = Instant::now();
    let mut paths = find_all();
    let total = paths.len();
    if !full {
        let library = LIBRARY.read().expect("the library lock is never poisoned");
        paths.retain(|path, _| !library.contains(path));
    }
    LOADED_SONGS.store(total - paths.len(), Ordering::Relaxed);
    TOTAL_SONGS.store(total, Ordering::Relaxed);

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
    state::save_cache();

    publish(host);
    LOADED.store(true, Ordering::Release);
    info!("Refreshed in {:?}", started.elapsed());
}

/// Every level in the configured folders, and whether it is WIP.
fn find_all() -> BTreeMap<PathBuf, bool> {
    let roots: Vec<(PathBuf, bool)> = {
        let config = state::config();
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
fn load_all(host: &Host, paths: BTreeMap<PathBuf, bool>) -> Vec<(PathBuf, Entry)> {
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
            LOADED_SONGS.fetch_add(1, Ordering::Relaxed);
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

fn load(loader: &Loader, path: &Path, wip: bool) -> Option<Entry> {
    match loader.load(path, wip) {
        Ok(level) => Some(Entry {
            id: level.level_id.clone(),
            folder: level.folder.clone(),
            wip,
            object: Arc::new(level),
        }),
        Err(error) => {
            warn!("Cannot load {}: {error:#}", path.display());
            None
        }
    }
}

/// Fills the custom packs, puts them in the game's repositories and runs the
/// events.
fn publish(host: &Host) {
    // Not locked during the events, because their handlers look levels up.
    let (custom, wip): (Vec<Level>, Vec<Level>) = {
        let library = LIBRARY.read().expect("the library lock is never poisoned");
        let levels = |wip: bool| {
            library
                .iter()
                .filter(|(_, level)| level.wip == wip)
                .map(|(_, level)| level.object.clone())
                .collect()
        };
        (levels(false), levels(true))
    };
    for (pack, levels) in [(&host.custom_pack, &custom), (&host.wip_pack, &wip)] {
        let levels: Vec<Gc<BeatmapLevel>> = levels.iter().map(|level| level.level()).collect();
        let mut pack = pack.as_weak();
        if let Some(pack) = pack.as_mut() {
            repository::set_levels(pack, &levels);
            repository::sort_levels(pack);
        }
    }
    refresh_level_packs_of(host);

    let all = all();
    main_thread::run_and_wait(move || SONGS_LOADED.invoke(&all));
}

/// Puts the custom packs back in the game's repository of all loaded levels.
pub fn refresh_level_packs() {
    if let Some(host) = instance() {
        refresh_level_packs_of(&host);
    }
}

fn refresh_level_packs_of(host: &Host) {
    let current = host
        .levels_model
        .as_weak()
        .as_ref()
        .map(|model| model._allLoadedBeatmapLevelsRepository)
        .unwrap_or_default();
    {
        let mut all_loaded = ALL_LOADED.lock().expect("the all loaded lock is never poisoned");
        if all_loaded.as_ref().is_none_or(|all| all.object.as_weak() != current) {
            *all_loaded = Repository::wrap(current);
        }
        let mut repository = host.repository.lock().expect("the repository lock is never poisoned");
        if let Some(all_loaded) = all_loaded.as_mut() {
            for pack in repository.packs() {
                all_loaded.remove_level_pack(pack);
            }
        }
        repository.clear_level_packs();
        repository.add_level_pack(host.custom_pack.as_weak());
        repository.add_level_pack(host.wip_pack.as_weak());
    }

    main_thread::run_and_wait(|| CUSTOM_LEVEL_PACKS_WILL_REFRESH.invoke(&()));

    {
        let mut all_loaded = ALL_LOADED.lock().expect("the all loaded lock is never poisoned");
        let mut repository = host.repository.lock().expect("the repository lock is never poisoned");
        repository.fix_backing_dictionaries();
        if let Some(all_loaded) = all_loaded.as_mut() {
            for pack in repository.packs() {
                all_loaded.add_level_pack(pack);
            }
            all_loaded.fix_backing_dictionaries();
        }
    }

    main_thread::run_and_wait(|| CUSTOM_LEVEL_PACKS_REFRESHED.invoke(&()));
}

fn delete_now(path: &Path) {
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

    let object = level.object.clone();
    main_thread::run_and_wait(move || SONG_WILL_BE_DELETED.invoke(&object));
    for path in [&path, &level.folder] {
        if let Err(error) = remove(path) {
            warn!("Cannot delete {}: {error}", path.display());
        }
    }
    LIBRARY
        .write()
        .expect("the library lock is never poisoned")
        .remove(&path);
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

pub fn preferred_level_path(wip: bool) -> PathBuf {
    state::config().preferred_level_path(wip).to_owned()
}

/// Adds a folder to load levels from, and saves the config if it is new.
pub fn add_level_path(path: &Path, wip: bool) {
    state::update_config(|config| {
        let added = config.add_level_path(path, wip);
        if !added {
            info!("{} is already a level folder", path.display());
        }
        added
    });
}

/// Removes a folder to load levels from, and saves the config if it was there.
pub fn remove_level_path(path: &Path, wip: bool) {
    state::update_config(|config| {
        let removed = config.remove_level_path(path, wip);
        if !removed {
            info!("{} is not a level folder", path.display());
        }
        removed
    });
}
