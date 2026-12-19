//! `RuntimeSongLoader.cpp`: finds, loads and publishes custom levels.

use std::collections::BTreeMap;
use std::io::ErrorKind;
use std::iter;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex, RwLock};
use std::time::Instant;

use bs_cordl::GlobalNamespace::{BeatmapLevel, BeatmapLevelPack, BeatmapLevelsModel, BeatmapLevelsRepository};
use bs_cordl::UnityEngine::Sprite;
use quest_hook::libil2cpp::{Gc, SafePtr, thread};
use song_load_rs::library::{self, Library, Skipped, find_levels};
use song_load_rs::refresh::{Refresh, RefreshQueue};
use log::{error, info, warn};
use songcore_il2cpp::main_thread;

use crate::event::Event;
use crate::loader::{CustomLevel, LevelLoader};
use crate::repository::{self, Repository};
use crate::{assets, state};

const MAX_THREAD_COUNT: usize = 8;

pub type Level = Arc<CustomLevel>;

pub static SONGS_WILL_REFRESH: Event<()> = Event::new();
pub static SONGS_LOADED: Event<Vec<Level>> = Event::new();
pub static CUSTOM_LEVEL_PACKS_WILL_REFRESH: Event<()> = Event::new();
pub static CUSTOM_LEVEL_PACKS_REFRESHED: Event<()> = Event::new();
pub static SONG_WILL_BE_DELETED: Event<Level> = Event::new();
pub static SONG_DELETED: Event<()> = Event::new();

/// A refresh that can be waited for.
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

type Entry = library::Level<Level>;

#[derive(Default)]
struct Collections {
    /// `_customLevels` and `_customWIPLevels`: what a refresh that is not full
    /// reuses, and what deleting removes from.
    loaded: Library<Level>,
    /// What the lookups see. As in the C++, it changes only when a refresh
    /// ends, so a deleted level is found until then.
    published: Library<Level>,
}

pub struct SongLoader {
    loader: LevelLoader,
    levels_model: SafePtr<BeatmapLevelsModel>,
    custom_pack: SafePtr<BeatmapLevelPack>,
    wip_pack: SafePtr<BeatmapLevelPack>,
    repository: Mutex<Repository>,
    collections: RwLock<Collections>,
    refreshes: Mutex<RefreshQueue<(), Completion>>,
    loaded: AtomicBool,
    total_songs: AtomicUsize,
    loaded_songs: AtomicUsize,
}

static INSTANCE: RwLock<Option<Arc<SongLoader>>> = RwLock::new(None);
/// The game's `_allLoadedBeatmapLevelsRepository`, with its pack list.
static ALL_LOADED: Mutex<Option<Repository>> = Mutex::new(None);

pub fn instance() -> Option<Arc<SongLoader>> {
    INSTANCE.read().expect("the songs lock is never poisoned").clone()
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
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default();
    let mut april_first = false;
    let seconds = now.as_secs() as libc::time_t;
    let mut local: libc::tm = unsafe { std::mem::zeroed() };
    // SAFETY: both pointers are valid for the call.
    if !unsafe { libc::localtime_r(&seconds, &mut local) }.is_null() {
        april_first = local.tm_mday == 1 && local.tm_mon == 3;
    }
    april_first || now.subsec_nanos().is_multiple_of(20)
}

impl SongLoader {
    /// The ctor and `Initialize`. A second instance does nothing.
    pub fn initialize(loader: LevelLoader, levels_model: Gc<BeatmapLevelsModel>) {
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
        let songs = Arc::new(Self {
            loader,
            levels_model: SafePtr::new(levels_model),
            custom_pack,
            wip_pack,
            repository: Mutex::new(repository),
            collections: RwLock::default(),
            refreshes: Mutex::default(),
            loaded: AtomicBool::new(false),
            total_songs: AtomicUsize::new(0),
            loaded_songs: AtomicUsize::new(0),
        });
        *INSTANCE.write().expect("the songs lock is never poisoned") = Some(songs.clone());
        songs.refresh_songs(true);
    }

    pub fn dispose() {
        let Some(songs) = INSTANCE.write().expect("the songs lock is never poisoned").take() else {
            return;
        };
        songs.collections.write().expect("the collections lock is never poisoned").loaded = Library::default();
    }

    pub fn are_songs_loaded(&self) -> bool {
        self.loaded.load(Ordering::Acquire)
    }

    pub fn are_songs_refreshing(&self) -> bool {
        self.refreshes.lock().expect("the refreshes lock is never poisoned").running()
    }

    pub fn progress(&self) -> f32 {
        self.loaded_songs.load(Ordering::Relaxed) as f32 / self.total_songs.load(Ordering::Relaxed) as f32
    }

    pub fn loaded_songs(&self) -> usize {
        self.loaded_songs.load(Ordering::Relaxed)
    }

    pub fn total_songs(&self) -> usize {
        self.total_songs.load(Ordering::Relaxed)
    }

    pub fn custom_pack(&self) -> Gc<BeatmapLevelPack> {
        self.custom_pack.as_weak()
    }

    pub fn wip_pack(&self) -> Gc<BeatmapLevelPack> {
        self.wip_pack.as_weak()
    }

    pub fn repository(&self) -> Gc<BeatmapLevelsRepository> {
        self.repository.lock().expect("the repository lock is never poisoned").object.as_weak()
    }

    pub fn with_repository<R>(&self, f: impl FnOnce(&mut Repository) -> R) -> R {
        f(&mut self.repository.lock().expect("the repository lock is never poisoned"))
    }

    /// `RefreshSongs`. A refresh asked for during another runs once that one
    /// ends; further requests join it, and any full request makes it full.
    pub fn refresh_songs(self: &Arc<Self>, full: bool) -> Completion {
        let completion = Completion::default();
        let refresh = self
            .refreshes
            .lock()
            .unwrap()
            .request(full, (), completion.clone());
        match refresh {
            Some(refresh) => {
                let songs = self.clone();
                thread::spawn_attached(move || songs.run_refreshes(refresh));
            }
            None => info!(
                "Refresh was requested while songs were refreshing, queueing up a new refresh for afterwards, or returning the already queued up refresh"
            ),
        }
        completion
    }

    fn run_refreshes(&self, first: Refresh<(), Completion>) {
        let mut next = Some(first);
        while let Some(refresh) = next {
            self.refresh_songs_internal(refresh.full);
            next = self.refreshes.lock().expect("the refreshes lock is never poisoned").finish();
            for done in refresh.done {
                done.finish();
            }
        }
    }

    fn refresh_songs_internal(&self, full: bool) {
        invoke_on_main_thread(|| SONGS_WILL_REFRESH.invoke(&()));

        let refresh_start = Instant::now();
        self.loaded.store(false, Ordering::Release);
        self.loaded_songs.store(0, Ordering::Relaxed);

        let levels = find_all();

        if full {
            self.collections.write().expect("the collections lock is never poisoned").loaded = Library::default();
        }

        let load_start = Instant::now();
        let count = levels.len();
        let workers = count.clamp(1, MAX_THREAD_COUNT);
        self.total_songs.store(count, Ordering::Relaxed);
        info!("Now going to load {count} levels on {workers} threads");

        let queue = Mutex::new(levels.into_iter());
        let loaded: Vec<(PathBuf, Entry)> = std::thread::scope(|scope| {
            let workers: Vec<_> = (0..workers)
                // SAFETY: the thread detaches when the closure returns.
                .map(|_| scope.spawn(|| unsafe { thread::attached_invoke(|| self.worker(&queue)) }))
                .collect();
            workers
                .into_iter()
                .flat_map(|worker| worker.join().expect("loading does not panic"))
                .collect()
        });
        self.collections.write().expect("the collections lock is never poisoned").loaded.extend(loaded);

        let (custom, wip): (Vec<Level>, Vec<Level>) = {
            let collections = self.collections.read().expect("the collections lock is never poisoned");
            let levels = |wip: bool| {
                collections
                    .loaded
                    .iter()
                    .filter(|(_, entry)| entry.wip == wip)
                    .map(|(_, entry)| entry.object.clone())
                    .collect()
            };
            (levels(false), levels(true))
        };
        let actual = custom.len() + wip.len();
        let elapsed = load_start.elapsed();
        if elapsed.as_millis() > 0 {
            info!("Loaded {count} (actual: {actual}) songs in {}ms", elapsed.as_millis());
        } else {
            info!(
                "Loaded {count} (actual: {actual}) songs in {}us",
                elapsed.as_nanos() as f32 / 1000.0
            );
        }

        state::save_cache();

        let update_start = Instant::now();
        let levels_of = |levels: &[Level]| -> Vec<Gc<BeatmapLevel>> { levels.iter().map(|level| level.level()).collect() };
        for (pack, levels) in [(&self.custom_pack, &custom), (&self.wip_pack, &wip)] {
            let mut pack = pack.as_weak();
            if let Some(pack) = pack.as_mut() {
                repository::set_levels(pack, &levels_of(levels));
                repository::sort_levels(pack);
            }
        }

        {
            let mut collections = self.collections.write().expect("the collections lock is never poisoned");
            let published = collections
                .loaded
                .iter()
                .map(|(path, entry)| (path.to_owned(), entry.clone()))
                .collect();
            collections.published = published;
        }
        info!("Updated collections after load in {}ms", update_start.elapsed().as_millis());

        // On the worker, as in C++.
        self.refresh_level_packs();

        let all = self.all_levels();
        invoke_on_main_thread(move || SONGS_LOADED.invoke(&all));
        self.loaded.store(true, Ordering::Release);
        info!("Refresh performed in {}ms", refresh_start.elapsed().as_millis());
    }

    /// Loads levels from `queue` until it is empty. Those that fail are logged
    /// and left out.
    fn worker(&self, queue: &Mutex<std::collections::btree_map::IntoIter<PathBuf, bool>>) -> Vec<(PathBuf, Entry)> {
        let next = || queue.lock().expect("the load queue lock is never poisoned").next();
        iter::from_fn(next)
            .filter_map(|(path, wip)| self.load(path, wip))
            .collect()
    }

    fn load(&self, path: PathBuf, wip: bool) -> Option<(PathBuf, Entry)> {
        let start = Instant::now();
        let existing = {
            let collections = self.collections.read().expect("the collections lock is never poisoned");
            collections.loaded.by_path(&path).map(|(_, entry)| entry.clone())
        };
        let result = match existing {
            Some(entry) => Ok(Some(entry)),
            None => self.loader.load(&path, wip).map(|level| {
                level.map(|level| Entry {
                    id: level.level_id.clone(),
                    folder: path.clone(),
                    wip,
                    object: Arc::new(level),
                })
            }),
        };
        match result {
            Ok(entry) => {
                if entry.is_none() {
                    warn!("Somehow failed to load song at path {}", path.display());
                }
                let elapsed = start.elapsed();
                if elapsed.as_millis() > 0 {
                    info!("Loaded song in {}ms", elapsed.as_millis());
                } else {
                    info!("Loaded song in {}us", elapsed.as_nanos() as f32 / 1000.0);
                }
                self.loaded_songs.fetch_add(1, Ordering::Relaxed);
                Some((path, entry?))
            }
            Err(err) => {
                error!(
                    "Caught exception while loading song @ path '{}', song will be skipped! what: {err}",
                    path.display()
                );
                self.total_songs.fetch_sub(1, Ordering::Relaxed);
                None
            }
        }
    }

    /// `RefreshLevelPacks`.
    pub fn refresh_level_packs(&self) {
        let current = self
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
            let mut repository = self.repository.lock().expect("the repository lock is never poisoned");
            if let Some(all_loaded) = all_loaded.as_mut() {
                for pack in repository.packs() {
                    all_loaded.remove_level_pack(pack);
                }
            }
            repository.clear_level_packs();
            repository.add_level_pack(self.custom_pack.as_weak());
            repository.add_level_pack(self.wip_pack.as_weak());
        }

        invoke_on_main_thread(|| CUSTOM_LEVEL_PACKS_WILL_REFRESH.invoke(&()));

        {
            let mut all_loaded = ALL_LOADED.lock().expect("the all loaded lock is never poisoned");
            let mut repository = self.repository.lock().expect("the repository lock is never poisoned");
            repository.fix_backing_dictionaries();
            if let Some(all_loaded) = all_loaded.as_mut() {
                for pack in repository.packs() {
                    all_loaded.add_level_pack(pack);
                }
                all_loaded.fix_backing_dictionaries();
            }
        }

        invoke_on_main_thread(|| CUSTOM_LEVEL_PACKS_REFRESHED.invoke(&()));
    }

    /// `DeleteSong`, on its own thread.
    pub fn delete_song(self: &Arc<Self>, path: PathBuf) -> Completion {
        let completion = Completion::default();
        let songs = self.clone();
        let done = completion.clone();
        thread::spawn_attached(move || {
            songs.delete_song_internal(&path);
            done.finish();
        });
        completion
    }

    fn delete_song_internal(&self, path: &Path) {
        info!("Deleting song @ path {}", path.display());
        let found = {
            let collections = self.collections.read().expect("the collections lock is never poisoned");
            collections.loaded.by_path(path).map(|(_, entry)| entry.object.clone())
        };
        let Some(level) = found else {
            warn!(
                "Level with path {} was attempted to be deleted, but it couldn't be found in the songloader dictionaries! returning...",
                path.display()
            );
            return;
        };

        invoke_on_main_thread(move || SONG_WILL_BE_DELETED.invoke(&level));

        if let Err(err) = std::fs::remove_dir_all(path)
            && err.kind() != std::io::ErrorKind::NotFound
        {
            warn!("Error occurred during removal of {}: {err}", path.display());
        }
        let removed = self.collections.write().expect("the collections lock is never poisoned").loaded.remove(path).is_some();
        if !removed {
            warn!("Failed to remove beatmap for {} from dictionary!", path.display());
        }

        // A refresh follows a delete, so the lookups keep the level until then.
        invoke_on_main_thread(|| SONG_DELETED.invoke(&()));
    }

    /// Levels that are not WIP first.
    pub fn all_levels(&self) -> Vec<Level> {
        let collections = self.collections.read().expect("the collections lock is never poisoned");
        collections.published.iter().map(|(_, entry)| entry.object.clone()).collect()
    }

    /// The level loaded from `path`, or else the published one there.
    pub fn level_by_path(&self, path: &Path) -> Option<Level> {
        let collections = self.collections.read().expect("the collections lock is never poisoned");
        collections
            .loaded
            .by_path(path)
            .or_else(|| collections.published.by_path(path))
            .map(|(_, entry)| entry.object.clone())
    }

    /// Ignores case, as does [`SongLoader::level_by_hash`].
    pub fn level_by_id(&self, level_id: &str) -> Option<Level> {
        let collections = self.collections.read().expect("the collections lock is never poisoned");
        collections.published.by_id(level_id).map(|entry| entry.object.clone())
    }

    pub fn level_by_hash(&self, hash: &str) -> Option<Level> {
        let collections = self.collections.read().expect("the collections lock is never poisoned");
        collections.published.by_hash(hash).map(|entry| entry.object.clone())
    }

    pub fn level_by_function(&self, predicate: impl Fn(&Level) -> bool) -> Option<Level> {
        let collections = self.collections.read().expect("the collections lock is never poisoned");
        collections
            .published
            .iter()
            .map(|(_, entry)| &entry.object)
            .find(|level| predicate(level))
            .cloned()
    }
}

/// `CollectLevels` over every configured folder: each level, and whether it
/// is WIP. A level under both kinds of folder keeps the first one's.
fn find_all() -> BTreeMap<PathBuf, bool> {
    let roots: Vec<(PathBuf, bool)> = {
        let config = state::config();
        [false, true]
            .into_iter()
            .flat_map(|wip| config.level_paths(wip).iter().map(move |path| (path.clone(), wip)))
            .collect()
    };

    let mut levels = BTreeMap::new();
    for (root, wip) in roots {
        let found = find_levels(&root, &mut |path, reason| match reason {
            Skipped::NoInfo => warn!(
                "Possible song folder '{}' had no info.dat file! skipping...",
                path.display()
            ),
            Skipped::Unreadable(err) => {
                warn!("Failed to get iterator for directory {}: {err}", path.display())
            }
        });
        match found {
            Ok(found) => {
                for path in found {
                    levels.entry(path).or_insert(wip);
                }
            }
            Err(err) if err.kind() == ErrorKind::NotFound => warn!(
                "Attempted to load songs from folder '{}' but it did not exist! skipping...",
                root.display()
            ),
            Err(err) => warn!("Failed to get iterator for directory {}: {err}", root.display()),
        }
    }
    levels
}

/// `EVENT_MAIN_THREAD_INVOKE_WRAPPER`: run on the main thread and wait.
fn invoke_on_main_thread(job: impl FnOnce() + Send + 'static) {
    main_thread::run_and_wait(job);
}

// API wrappers that tolerate a missing loader, as `SongCore.cpp` does.

pub fn refresh_songs(full: bool) -> Completion {
    instance().map_or_else(Completion::done, |songs| songs.refresh_songs(full))
}

pub fn refresh_level_packs() {
    if let Some(songs) = instance() {
        songs.refresh_level_packs();
    }
}

pub fn delete_song(path: PathBuf) -> Completion {
    instance().map_or_else(Completion::done, |songs| songs.delete_song(path))
}

pub fn are_songs_refreshing() -> bool {
    instance().is_some_and(|songs| songs.are_songs_refreshing())
}

pub fn are_songs_loaded() -> bool {
    instance().is_some_and(|songs| songs.are_songs_loaded())
}

pub fn load_progress() -> f32 {
    instance().map_or(0.0, |songs| songs.progress())
}

/// Loaded and total song counts of the current refresh.
pub fn load_counts() -> (usize, usize) {
    instance().map_or((0, 0), |songs| (songs.loaded_songs(), songs.total_songs()))
}

pub fn all_levels() -> Vec<Level> {
    instance().map(|songs| songs.all_levels()).unwrap_or_default()
}

pub fn level_by_path(path: &Path) -> Option<Level> {
    instance()?.level_by_path(path)
}

pub fn level_by_id(level_id: &str) -> Option<Level> {
    instance()?.level_by_id(level_id)
}

pub fn level_by_hash(hash: &str) -> Option<Level> {
    instance()?.level_by_hash(hash)
}

/// The custom level whose `BeatmapLevel` is `level`.
pub fn level_by_object(level: Gc<BeatmapLevel>) -> Option<Level> {
    let id = level.as_ref()?.levelID.as_ref()?.to_string_lossy();
    let found = level_by_id(&id)?;
    (found.level() == level).then_some(found)
}

pub fn preferred_level_path(wip: bool) -> PathBuf {
    state::config().preferred_level_path(wip).to_owned()
}

/// `AddLevelPath`.
pub fn add_level_path(path: &Path, wip: bool) {
    state::update_config(|config| {
        let added = config.add_level_path(path, wip);
        if !added {
            info!("Path {} was already in the target collection, not adding again", path.display());
        }
        added
    });
}

/// `RemoveLevelPath`.
pub fn remove_level_path(path: &Path, wip: bool) {
    state::update_config(|config| {
        let removed = config.remove_level_path(path, wip);
        if !removed {
            info!("Path {} wasn't in the target collection, nothing will happen", path.display());
        }
        removed
    });
}
