//! The song loader, which has all state of one run of the game, and the Zenject
//! service that owns it.

use std::num::NonZero;
use std::ptr;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex, RwLock, Weak};
use std::thread;

use anyhow::{Context, Result};
use bs_cordl::GlobalNamespace::{
    AppStaticSettingsSO, BeatmapCharacteristicCollection, BeatmapLevel, BeatmapLevelsModel,
    GameScenesManager,
};
use bs_cordl::Zenject::DiContainer;
use lapiz_rs::task::UnityExecutor;
use quest_hook::libil2cpp::{Gc, Il2CppObject, NonNullGc, SafePtr, unsafe_impl_reference_type};
use song_load_rs::library::Library;
use song_load_rs::queue::{RefreshQueue, Scope};
use song_load_rs::refresh::LevelLoader;

use super::events::Events;
use super::level::{CustomLevel, LevelFactory};
use super::packs::Packs;
use super::refresh::Waiting;
use crate::characteristics::Characteristics;
use crate::config::CONFIG;
use crate::runtime::Runtime;
use crate::zenject;

const CACHE_FILE: &str =
    "/sdcard/ModData/com.beatgames.beatsaber/Mods/SongCore/LevelCache.json";

/// For the C ABI, which has no loader to pass. Everything else gets the loader from
/// Zenject.
static CURRENT: RwLock<Weak<SongLoader>> = RwLock::new(Weak::new());

/// The C++ custom type that Zenject makes in the App container, as declared in
/// `cpp/include/SongLoader/RuntimeSongLoader.hpp`. Inject it into an affinity
/// hook, and get the loader with [`SongLoader::of`].
#[repr(C)]
pub struct RuntimeSongLoader {
    object: Il2CppObject,
    /// From `Arc::into_raw`, and owned until the object is collected. Null if
    /// the loader could not be made.
    songs: *const SongLoader,
}
unsafe_impl_reference_type!(in quest_hook::libil2cpp for RuntimeSongLoader.object => "SongCore::SongLoader"."RuntimeSongLoader");

// The C++ asserts the same.
const _: () = assert!(size_of::<RuntimeSongLoader>() == 24);

/// Finds, loads, keeps and deletes the levels of one run of the game. A soft
/// restart makes a new one.
pub struct SongLoader {
    /// `None` until the first refresh is done. Each one that finds changes replaces it.
    library: RwLock<Option<Arc<Library<CustomLevel>>>>,
    pub events: Events,
    pub(super) loader: LevelLoader,
    pub(super) factory: LevelFactory,
    pub characteristics: Arc<Characteristics>,
    pub(super) model: SafePtr<BeatmapLevelsModel>,
    /// `None` if the game does not have one.
    pub(super) scenes: Option<SafePtr<GameScenesManager>>,
    /// The game's main thread. Work on it is cancelled when the game restarts.
    pub main: UnityExecutor,
    /// For everything else. Its work holds the loader, so it is done when both are freed.
    pub(super) background: Runtime,
    pub packs: Packs,

    pub(super) queue: Mutex<RefreshQueue<Waiting>>,
    /// Whether to publish the packs in the next frame, because those of mods changed.
    pub(super) packs_changed: AtomicBool,
    /// Whether the map that the game is preparing is of a custom level, whose obstacles it
    /// must not merge. For `hooks::obstacle_merging`.
    pub keep_obstacles: AtomicBool,
}

impl SongLoader {
    /// The running game's loader, for the C ABI. `None` before the game starts.
    pub fn current() -> Option<Arc<Self>> {
        CURRENT.read().expect("the loader lock is never poisoned").upgrade()
    }

    /// The loader in an injected service. `None` if there is no service, or it
    /// could not make its loader, which it has logged.
    pub fn of(service: Gc<RuntimeSongLoader>) -> Option<Arc<Self>> {
        let songs = service.as_ref()?.songs;
        if songs.is_null() {
            return None;
        }
        // SAFETY: the service owns a reference, and is alive.
        unsafe {
            Arc::increment_strong_count(songs);
            Some(Arc::from_raw(songs))
        }
    }

    /// `container` is the App container, with everything bound. Main thread.
    pub fn new(container: NonNullGc<DiContainer>) -> Result<Arc<Self>> {
        let characteristics = Characteristics::new(
            zenject::resolve::<BeatmapCharacteristicCollection>(container)?,
            zenject::resolve::<AppStaticSettingsSO>(container)?,
        );
        let scenes = zenject::try_resolve::<GameScenesManager>(container)?;
        let config = CONFIG.read().expect("the config lock is never poisoned");
        let unpack_folder = config.unpack_folder();
        drop(config);
        Ok(Arc::new(SongLoader {
            library: RwLock::default(),
            events: Events::new(),
            loader: LevelLoader::new(CACHE_FILE.into(), unpack_folder, thread_count()),
            factory: LevelFactory::new(container)?,
            characteristics,
            model: SafePtr::new(zenject::resolve(container)?),
            scenes: scenes.as_nonnull().map(SafePtr::new),
            main: UnityExecutor::resolve(zenject::to_lapiz(container))?
                .context("the main-thread executor is not bound")?,
            background: Runtime::new()?,
            packs: Packs::new()?,
            queue: Mutex::default(),
            packs_changed: AtomicBool::new(false),
            keep_obstacles: AtomicBool::new(false),
        }))
    }

    /// Loads every level. Zenject's `Initialize`.
    pub fn start(self: &Arc<Self>) {
        *CURRENT.write().expect("the loader lock is never poisoned") = Arc::downgrade(self);
        self.refresh(Scope::New, Box::new(|_| ()));
        self.background.spawn(self.clone().refresh_wip_levels());
    }

    /// Ends the work and forgets every level, because the game ends. Zenject's
    /// `Dispose`, on the main thread.
    pub fn stop(&self) {
        let mut current = CURRENT.write().expect("the loader lock is never poisoned");
        // A new game may have started already.
        if ptr::eq(current.as_ptr(), self) {
            *current = Weak::new();
        }
        drop(current);
        self.cancel();
        self.replace_library(None);
    }

    /// The levels, or `None` before the first refresh is done. For several questions,
    /// ask the same library, so that the answers fit together.
    pub fn library(&self) -> Option<Arc<Library<CustomLevel>>> {
        self.library.read().expect("the library lock is never poisoned").clone()
    }

    /// Returns the old library.
    pub(super) fn replace_library(
        &self,
        library: Option<Arc<Library<CustomLevel>>>,
    ) -> Option<Arc<Library<CustomLevel>>> {
        let mut current = self.library.write().expect("the library lock is never poisoned");
        std::mem::replace(&mut *current, library)
    }

    /// For a single question.
    pub fn level_by_id(&self, id: &str) -> Option<Arc<CustomLevel>> {
        self.library()?.by_id(id).cloned()
    }

    /// The custom level behind one of the game's. `None` for any other.
    pub fn level_of(&self, level: Gc<BeatmapLevel>) -> Option<Arc<CustomLevel>> {
        let id = level.as_ref()?.levelID;
        self.level_by_id(&id.as_ref()?.to_string_lossy())
    }

    /// How many levels the refresh has finished, and how many there are.
    pub fn progress(&self) -> (usize, usize) {
        self.loader.progress()
    }
}

/// How many threads may load levels at once. At least 2, because a thread often waits
/// for a file.
fn thread_count() -> usize {
    // The game's main and render threads need a core each.
    const RESERVED: usize = 2;
    let cores = thread::available_parallelism().map_or(1, NonZero::get);
    cores.saturating_sub(RESERVED).max(2)
}
