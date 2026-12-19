//! `RuntimeSongLoader.cpp`: finds, loads and publishes custom levels.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex, RwLock};
use std::time::Instant;

use bs_cordl::GlobalNamespace::{BeatmapLevel, BeatmapLevelPack, BeatmapLevelsModel, BeatmapLevelsRepository};
use bs_cordl::UnityEngine::Sprite;
use quest_hook::libil2cpp::{Gc, SafePtr, thread};
use song_load_rs::collect::{self, Levels, Warning};
use songcore_il2cpp::{log_error, log_info, log_warn, main_thread};

use crate::event::Event;
use crate::loader::{CustomLevel, LevelLoader};
use crate::repository::{self, Repository};
use crate::util::{hash_from_level_id, lower};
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
        *self.0.0.lock().unwrap() = true;
        self.0.1.notify_all();
    }

    pub fn is_done(&self) -> bool {
        *self.0.0.lock().unwrap()
    }

    pub fn wait(&self) {
        let mut done = self.0.0.lock().unwrap();
        while !*done {
            done = self.0.1.wait(done).unwrap();
        }
    }

    pub fn done() -> Self {
        let completion = Self::default();
        completion.finish();
        completion
    }
}

#[derive(Default)]
struct RefreshState {
    current: Option<Completion>,
    queued: Option<(bool, Completion)>,
}

/// One folder's levels, in insertion order like the C# dictionary.
#[derive(Default)]
struct SongDict {
    levels: HashMap<PathBuf, (u64, Level)>,
    next: u64,
}

impl SongDict {
    fn get(&self, path: &Path) -> Option<Level> {
        self.levels.get(path).map(|(_, level)| level.clone())
    }

    fn try_add(&mut self, level: Level) {
        let next = self.next;
        if let std::collections::hash_map::Entry::Vacant(entry) = self.levels.entry(level.path.clone()) {
            entry.insert((next, level));
            self.next += 1;
        }
    }

    fn values(&self) -> Vec<Level> {
        let mut values: Vec<_> = self.levels.values().cloned().collect();
        values.sort_by_key(|(order, _)| *order);
        values.into_iter().map(|(_, level)| level).collect()
    }
}

#[derive(Default)]
struct Collections {
    custom: SongDict,
    wip: SongDict,
    all: Vec<Level>,
    by_id: HashMap<String, Level>,
    by_hash: HashMap<String, Level>,
}

pub struct SongLoader {
    loader: LevelLoader,
    levels_model: SafePtr<BeatmapLevelsModel>,
    custom_pack: SafePtr<BeatmapLevelPack>,
    wip_pack: SafePtr<BeatmapLevelPack>,
    repository: Mutex<Repository>,
    collections: RwLock<Collections>,
    refresh: Mutex<RefreshState>,
    loaded: AtomicBool,
    total_songs: AtomicUsize,
    loaded_songs: AtomicUsize,
}

static INSTANCE: RwLock<Option<Arc<SongLoader>>> = RwLock::new(None);
/// The game's `_allLoadedBeatmapLevelsRepository`, with its pack list.
static ALL_LOADED: Mutex<Option<Repository>> = Mutex::new(None);

pub fn instance() -> Option<Arc<SongLoader>> {
    INSTANCE.read().unwrap().clone()
}

/// The `LoadAllBeatmapLevelPacks` hook: SongCore adds its packs to this.
pub fn set_all_loaded_repository(repository: Gc<BeatmapLevelsRepository>) {
    let mut wrapped = Repository::wrap(repository);
    if let Some(wrapped) = wrapped.as_mut() {
        wrapped.fix_backing_dictionaries();
    }
    *ALL_LOADED.lock().unwrap() = wrapped;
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
            log_error("Failed to create the custom level packs");
            return;
        };
        let songs = Arc::new(Self {
            loader,
            levels_model: SafePtr::new(levels_model),
            custom_pack,
            wip_pack,
            repository: Mutex::new(repository),
            collections: RwLock::default(),
            refresh: Mutex::default(),
            loaded: AtomicBool::new(false),
            total_songs: AtomicUsize::new(0),
            loaded_songs: AtomicUsize::new(0),
        });
        *INSTANCE.write().unwrap() = Some(songs.clone());
        songs.refresh_songs(true);
    }

    pub fn dispose() {
        let Some(songs) = INSTANCE.write().unwrap().take() else {
            return;
        };
        let mut collections = songs.collections.write().unwrap();
        collections.custom = SongDict::default();
        collections.wip = SongDict::default();
    }

    pub fn are_songs_loaded(&self) -> bool {
        self.loaded.load(Ordering::Acquire)
    }

    pub fn are_songs_refreshing(&self) -> bool {
        self.refresh
            .lock()
            .unwrap()
            .current
            .as_ref()
            .is_some_and(|current| !current.is_done())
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
        self.repository.lock().unwrap().object.as_weak()
    }

    pub fn with_repository<R>(&self, f: impl FnOnce(&mut Repository) -> R) -> R {
        f(&mut self.repository.lock().unwrap())
    }

    /// `RefreshSongs`. A refresh asked for during another runs once that one
    /// ends; further requests join it, and any full request makes it full.
    pub fn refresh_songs(self: &Arc<Self>, full: bool) -> Completion {
        let mut state = self.refresh.lock().unwrap();
        if state.current.as_ref().is_some_and(|current| !current.is_done()) {
            log_info(
                "Refresh was requested while songs were refreshing, queueing up a new refresh for afterwards, or returning the already queued up refresh",
            );
            return match &mut state.queued {
                Some((queued_full, completion)) => {
                    if !*queued_full {
                        *queued_full = full;
                    }
                    completion.clone()
                }
                None => {
                    let completion = Completion::default();
                    state.queued = Some((full, completion.clone()));
                    completion
                }
            };
        }

        let completion = Completion::default();
        state.current = Some(completion.clone());
        drop(state);

        let songs = self.clone();
        let first = completion.clone();
        thread::spawn_attached(move || {
            let (mut full, mut current) = (full, first);
            loop {
                songs.refresh_songs_internal(full);
                let mut state = songs.refresh.lock().unwrap();
                current.finish();
                let Some((queued_full, queued)) = state.queued.take() else {
                    break;
                };
                state.current = Some(queued.clone());
                (full, current) = (queued_full, queued);
            }
        });
        completion
    }

    fn refresh_songs_internal(&self, full: bool) {
        invoke_on_main_thread(|| SONGS_WILL_REFRESH.invoke(&()));

        let refresh_start = Instant::now();
        self.loaded.store(false, Ordering::Release);
        self.loaded_songs.store(0, Ordering::Relaxed);

        let config = state::config();
        let mut levels = Levels::new();
        let warn = |warning: Warning| match warning {
            Warning::MissingRoot(root) => log_warn(&format!(
                "Attempted to load songs from folder '{}' but it did not exist! skipping...",
                root.display()
            )),
            Warning::Unreadable(root, error) => log_warn(&format!(
                "Failed to get iterator for directory {}: {error}",
                root.display()
            )),
            Warning::NoInfo(folder) => log_warn(&format!(
                "Possible song folder '{}' had no info.dat file! skipping...",
                folder.display()
            )),
        };
        collect::collect(&config.root_custom_level_paths, false, &mut levels, warn);
        collect::collect(&config.root_custom_wip_level_paths, true, &mut levels, warn);

        if full {
            let mut collections = self.collections.write().unwrap();
            collections.custom = SongDict::default();
            collections.wip = SongDict::default();
        }

        let load_start = Instant::now();
        let count = levels.len();
        let workers = count.clamp(1, MAX_THREAD_COUNT);
        self.total_songs.store(count, Ordering::Relaxed);
        log_info(&format!("Now going to load {count} levels on {workers} threads"));

        let queue = Mutex::new(levels.into_iter());
        std::thread::scope(|scope| {
            for _ in 0..workers {
                scope.spawn(|| {
                    // SAFETY: the thread detaches when the closure returns.
                    unsafe { thread::attached_invoke(|| self.worker(&queue)) }
                });
            }
        });

        let (custom, wip) = {
            let collections = self.collections.read().unwrap();
            (collections.custom.values(), collections.wip.values())
        };
        let actual = custom.len() + wip.len();
        let elapsed = load_start.elapsed();
        if elapsed.as_millis() > 0 {
            log_info(&format!("Loaded {count} (actual: {actual}) songs in {}ms", elapsed.as_millis()));
        } else {
            log_info(&format!(
                "Loaded {count} (actual: {actual}) songs in {}us",
                elapsed.as_nanos() as f32 / 1000.0
            ));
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
            let all: Vec<Level> = custom.iter().chain(&wip).cloned().collect();
            let mut by_id = HashMap::with_capacity(all.len());
            let mut by_hash = HashMap::with_capacity(all.len());
            for level in &all {
                let id = lower(&level.level_id);
                by_hash.insert(hash_from_level_id(&id).to_owned(), level.clone());
                by_id.insert(id, level.clone());
            }
            let mut collections = self.collections.write().unwrap();
            collections.all = all;
            collections.by_id = by_id;
            collections.by_hash = by_hash;
        }
        log_info(&format!(
            "Updated collections after load in {}ms",
            update_start.elapsed().as_millis()
        ));

        // On the worker, as in C++.
        self.refresh_level_packs();

        let all = self.all_levels();
        invoke_on_main_thread(move || SONGS_LOADED.invoke(&all));
        self.loaded.store(true, Ordering::Release);
        log_info(&format!(
            "Refresh performed in {}ms",
            refresh_start.elapsed().as_millis()
        ));
    }

    fn worker(&self, queue: &Mutex<std::collections::btree_map::IntoIter<PathBuf, bool>>) {
        loop {
            let Some((path, wip)) = queue.lock().unwrap().next() else {
                break;
            };
            let start = Instant::now();
            let existing = {
                let collections = self.collections.read().unwrap();
                let dict = if wip { &collections.wip } else { &collections.custom };
                dict.get(&path)
            };
            let result = match existing {
                Some(level) => Ok(Some(level)),
                None => self.loader.load(&path, wip).map(|level| level.map(Arc::new)),
            };
            match result {
                Ok(level) => {
                    match level {
                        Some(level) => {
                            let mut collections = self.collections.write().unwrap();
                            let dict = if wip { &mut collections.wip } else { &mut collections.custom };
                            dict.try_add(level);
                        }
                        None => log_warn(&format!("Somehow failed to load song at path {}", path.display())),
                    }
                    let elapsed = start.elapsed();
                    if elapsed.as_millis() > 0 {
                        log_info(&format!("Loaded song in {}ms", elapsed.as_millis()));
                    } else {
                        log_info(&format!("Loaded song in {}us", elapsed.as_nanos() as f32 / 1000.0));
                    }
                    self.loaded_songs.fetch_add(1, Ordering::Relaxed);
                }
                Err(error) => {
                    log_error(&format!(
                        "Caught exception while loading song @ path '{}', song will be skipped! what: {error}",
                        path.display()
                    ));
                    self.total_songs.fetch_sub(1, Ordering::Relaxed);
                }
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
            let mut all_loaded = ALL_LOADED.lock().unwrap();
            if all_loaded.as_ref().is_none_or(|all| all.object.as_weak() != current) {
                *all_loaded = Repository::wrap(current);
            }
            let mut repository = self.repository.lock().unwrap();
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
            let mut all_loaded = ALL_LOADED.lock().unwrap();
            let mut repository = self.repository.lock().unwrap();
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
        log_info(&format!("Deleting song @ path {}", path.display()));
        let found = {
            let collections = self.collections.read().unwrap();
            if let Some(level) = collections.custom.get(path) {
                Some((false, level))
            } else {
                collections.wip.get(path).map(|level| (true, level))
            }
        };
        let Some((wip, level)) = found else {
            log_warn(&format!(
                "Level with path {} was attempted to be deleted, but it couldn't be found in the songloader dictionaries! returning...",
                path.display()
            ));
            return;
        };

        invoke_on_main_thread(move || SONG_WILL_BE_DELETED.invoke(&level));

        if let Err(error) = std::fs::remove_dir_all(path)
            && error.kind() != std::io::ErrorKind::NotFound
        {
            log_warn(&format!("Error occurred during removal of {}: {error}", path.display()));
        }
        let removed = {
            let mut collections = self.collections.write().unwrap();
            let dict = if wip { &mut collections.wip } else { &mut collections.custom };
            dict.levels.remove(path).is_some()
        };
        if !removed {
            log_warn(&format!("Failed to remove beatmap for {} from dictionary!", path.display()));
        }

        // A refresh follows a delete, so the lookups keep the level until then.
        invoke_on_main_thread(|| SONG_DELETED.invoke(&()));
    }

    pub fn all_levels(&self) -> Vec<Level> {
        self.collections.read().unwrap().all.clone()
    }

    pub fn level_by_path(&self, path: &Path) -> Option<Level> {
        let collections = self.collections.read().unwrap();
        collections
            .custom
            .get(path)
            .or_else(|| collections.wip.get(path))
            .or_else(|| collections.all.iter().find(|level| level.path == path).cloned())
    }

    pub fn level_by_id(&self, level_id: &str) -> Option<Level> {
        self.collections.read().unwrap().by_id.get(&lower(level_id)).cloned()
    }

    pub fn level_by_hash(&self, hash: &str) -> Option<Level> {
        self.collections.read().unwrap().by_hash.get(&lower(hash)).cloned()
    }

    pub fn level_by_function(&self, predicate: impl Fn(&Level) -> bool) -> Option<Level> {
        self.collections.read().unwrap().all.iter().find(|level| predicate(level)).cloned()
    }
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

pub fn preferred_level_path() -> PathBuf {
    state::config().preferred_level_path()
}

pub fn preferred_wip_level_path() -> PathBuf {
    state::config().preferred_wip_level_path()
}

/// `AddLevelPath`.
pub fn add_level_path(path: &Path, wip: bool) {
    state::update_config(|config| {
        let paths = if wip { &mut config.root_custom_wip_level_paths } else { &mut config.root_custom_level_paths };
        if paths.iter().any(|existing| existing == path) {
            log_info(&format!(
                "Path {} was already in the target collection, not adding again",
                path.display()
            ));
            return false;
        }
        paths.push(path.to_path_buf());
        true
    });
}

/// `RemoveLevelPath`.
pub fn remove_level_path(path: &Path, wip: bool) {
    state::update_config(|config| {
        let paths = if wip { &mut config.root_custom_wip_level_paths } else { &mut config.root_custom_level_paths };
        let Some(index) = paths.iter().position(|existing| existing == path) else {
            log_info(&format!(
                "Path {} wasn't in the target collection, nothing will happen",
                path.display()
            ));
            return false;
        };
        paths.remove(index);
        true
    });
}
