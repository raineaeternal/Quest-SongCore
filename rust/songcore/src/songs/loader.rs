//! The song loader, which has all state of one run of the game, and the Zenject
//! service that owns it.

use std::ptr;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::Relaxed};
use std::sync::{Arc, Mutex, RwLock, Weak};

use anyhow::{Context, Result};
use bs_cordl::GlobalNamespace::{
    AppStaticSettingsSO, BeatmapCharacteristicCollection, BeatmapLevelsModel,
};
use bs_cordl::Zenject::DiContainer;
use lapiz_rs::task::UnityExecutor;
use log::error;
use quest_hook::libil2cpp::{Gc, Il2CppObject, NonNullGc, SafePtr, unsafe_impl_reference_type};
use song_load_rs::library::Library;
use song_load_rs::loader::LevelLoader;
use song_load_rs::refresh::RefreshQueue;

use super::completion::Completion;
use super::level::{CustomLevel, LevelFactory};
use super::packs::Packs;
use crate::characteristics::Characteristics;
use crate::zenject;

const CACHE_FILE: &str =
    "/sdcard/ModData/com.beatgames.beatsaber/Mods/SongCore/CachedSongData.json";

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
    pub levels: Library<CustomLevel>,
    pub(super) loader: LevelLoader,
    pub(super) factory: LevelFactory,
    pub characteristics: Arc<Characteristics>,
    model: SafePtr<BeatmapLevelsModel>,
    /// The game's main thread. Work on it is cancelled when the game restarts.
    pub main: UnityExecutor,
    pub packs: Packs,

    pub(super) refreshes: Mutex<RefreshQueue<Completion>>,
    /// Whether the last refresh that started is done, and there was one.
    pub(super) loaded: AtomicBool,
    pub(super) tried: AtomicUsize,
    pub(super) total: AtomicUsize,
}

/// The one static here. The C ABI has no loader to pass, so it needs the running
/// one. Everything else gets the loader from Zenject.
static CURRENT: RwLock<Weak<SongLoader>> = RwLock::new(Weak::new());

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
        Ok(Arc::new(SongLoader {
            levels: Library::default(),
            loader: LevelLoader::new(CACHE_FILE),
            factory: LevelFactory::new(container, characteristics.clone())?,
            characteristics,
            model: SafePtr::new(zenject::resolve(container)?),
            main: UnityExecutor::resolve(zenject::to_lapiz(container))?
                .context("the main-thread executor is not bound")?,
            packs: Packs::new()?,
            refreshes: Mutex::default(),
            loaded: AtomicBool::new(false),
            tried: AtomicUsize::new(0),
            total: AtomicUsize::new(0),
        }))
    }

    /// Loads every level. Zenject's `Initialize`.
    pub fn start(self: &Arc<Self>) {
        *CURRENT.write().expect("the loader lock is never poisoned") = Arc::downgrade(self);
        self.refresh(true);
    }

    /// Forgets every level, because the game ends. Zenject's `Dispose`.
    pub fn stop(&self) {
        let mut current = CURRENT.write().expect("the loader lock is never poisoned");
        // A new game may have started already.
        if ptr::eq(current.as_ptr(), self) {
            *current = Weak::new();
        }
        drop(current);
        self.levels.replace(Vec::new());
    }

    /// Whether every level is loaded, and no refresh has started since.
    pub fn are_songs_loaded(&self) -> bool {
        self.loaded.load(Relaxed)
    }

    /// How many levels the refresh has tried, and how many there are.
    pub fn counts(&self) -> (usize, usize) {
        (self.tried.load(Relaxed), self.total.load(Relaxed))
    }

    /// Gives the game the level packs again, in the next frame.
    pub fn refresh_level_packs(self: &Arc<Self>) {
        let songs = self.clone();
        self.main.spawn(async move { songs.publish_packs() });
    }

    /// Main thread.
    pub(super) fn publish_packs(&self) {
        if let Err(error) = self.packs.publish(&self.model) {
            error!("Cannot refresh the level packs: {error:#}");
        }
    }
}
