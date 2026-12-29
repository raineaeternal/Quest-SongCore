//! The song loader, which has all state of one run of the game, and the Zenject
//! service that owns it.

use std::mem;
use std::ptr;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex, RwLock, Weak};

use anyhow::{Context, Result};
use bs_cordl::GlobalNamespace::{
    AppStaticSettingsSO, BeatmapCharacteristicCollection, BeatmapLevel, GameScenesManager,
};
use bs_cordl::Zenject::DiContainer;
use lapiz_rs::task::UnityExecutor;
use log::{error, warn};
use quest_hook::libil2cpp::{Gc, Il2CppObject, NonNullGc, SafePtr, unsafe_impl_reference_type};
use song_load_rs::{LevelLoader, LevelProgress, Library, Scope};
use tokio::sync::mpsc::unbounded_channel;

use super::audio::SongAudio;
use super::events::{Events, Outcome};
use super::level::{CustomDifficulty, CustomLevel, LevelFactory};
use super::packs::Packs;
use super::refresh::{OnDone, Requests};
use crate::beatmap::{GameLevel, LevelsModel};
use crate::characteristics::Characteristics;
use crate::config::CONFIG;
use crate::icons::PathIcons;
use crate::runtime::{Runtime, assert_main_thread};
use crate::types::BeatmapKey;
use crate::zenject;

const CACHE_FILE: &str =
    "/sdcard/ModData/com.beatgames.beatsaber/Mods/SongCore/LevelCache.json";

/// How many levels to load at once. More than there are cores, because the threads mostly
/// wait for files.
// TODO: Check on a headset that this does not drop frames, above all while a first start
// hashes every level.
const THREADS: usize = 8;

/// For the C ABI, which has no loader to pass. Everything else gets the loader from
/// Zenject.
static CURRENT: RwLock<Weak<SongLoader>> = RwLock::new(Weak::new());

/// Mods that asked for a refresh while there was no loader. They stay here until the first
/// refresh of the next one ends, which tells them. Static because mods load before the game starts.
static EARLY: Mutex<Vec<OnDone>> = Mutex::new(Vec::new());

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
/// TODO: Split this into other types instead of being a global huge context?
pub struct SongLoader {
    /// Every custom level that is loaded, normal and WIP, with lookups by path, ID and hash. Get it
    /// with [`Self::library`].
    ///
    /// A library is immutable. A refresh that finds changes makes a new one, and replaces this. So
    /// whoever still has the old one can go on using it, and the lock is only held to clone or
    /// replace the `Arc`. `None` until the first refresh is done.
    library: RwLock<Option<Arc<Library<CustomLevel>>>>,
    pub(super) loader: LevelLoader,
    pub(super) requests: Mutex<Requests>,
    pub events: Events,

    pub packs: Packs,
    /// Whether the next refresh has to show the packs even if no level changed.
    pub(super) packs_changed: AtomicBool,

    pub characteristics: Arc<Characteristics>,
    pub audio: SongAudio,
    pub icons: PathIcons,
    pub(super) factory: LevelFactory,
    pub(super) model: SafePtr<LevelsModel>,
    /// `None` if the game does not have one.
    pub(super) scenes: Option<SafePtr<GameScenesManager>>,

    /// The game's main thread. Work on it is cancelled when the game restarts.
    pub main: UnityExecutor,
    /// For everything else. Its work holds the loader, so it is done when both are freed.
    pub(super) background: Runtime,
}

impl SongLoader {
    /// `container` is the App container, with everything bound. Logs an error. Main thread.
    pub fn new(container: NonNullGc<DiContainer>) -> Result<Arc<Self>> {
        Self::try_new(container).inspect_err(|error| {
            error!("Cannot make the song loader, so there are no custom levels: {error:#}");
            // Without a loader there is no first refresh to tell them.
            Self::end_early_requests(Outcome::Failed);
        })
    }

    fn try_new(container: NonNullGc<DiContainer>) -> Result<Arc<Self>> {
        // Zenject's containers are not thread-safe, and the packs need sprites.
        assert_main_thread();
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
            loader: LevelLoader::new(CACHE_FILE.into(), unpack_folder, THREADS),
            requests: Mutex::default(),
            events: Events::new(),
            packs: Packs::new().context("cannot make the level packs")?,
            packs_changed: AtomicBool::new(false),
            characteristics,
            audio: SongAudio::default(),
            icons: PathIcons::new().context("cannot make the icon cache")?,
            factory: LevelFactory::new(container).context("cannot make the level factory")?,
            model: SafePtr::new(zenject::resolve(container)?),
            scenes: scenes.as_nonnull().map(SafePtr::new),
            main: UnityExecutor::resolve(zenject::to_lapiz(container))
                .context("cannot resolve the main-thread executor")?
                .context("the main-thread executor is not bound")?,
            background: Runtime::new().context("cannot start the background threads")?,
        }))
    }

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

    /// Loads every level. Zenject's `Initialize`, on the main thread.
    pub fn start(self: &Arc<Self>) {
        let (scopes, requested) = unbounded_channel();
        self.requests().scopes = Some(scopes);
        self.background.spawn(self.clone().run_refreshes(requested));
        *CURRENT.write().expect("the loader lock is never poisoned") = Arc::downgrade(self);
        self.refresh(Scope::New, Box::new(Self::end_early_requests));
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
        self.set_library(None);
        self.icons.clear();
    }

    /// The levels, or `None` before the first refresh is done. For several questions,
    /// ask the same library, so that the answers fit together.
    pub fn library(&self) -> Option<Arc<Library<CustomLevel>>> {
        self.library.read().expect("the library lock is never poisoned").clone()
    }

    /// For a single question.
    pub fn level_by_id(&self, id: &str) -> Option<Arc<CustomLevel>> {
        self.library()?.by_id(id).cloned()
    }

    /// The custom level behind one of the game's. `None` for any other.
    pub fn level_of(&self, level: Gc<BeatmapLevel>) -> Option<Arc<CustomLevel>> {
        self.level_by_id(&GameLevel::of(level).as_ref()?.id())
    }

    /// The custom level and difficulty that `key` refers to. `None` for any other.
    pub fn difficulty(&self, key: &BeatmapKey) -> Option<CustomDifficulty> {
        let level = self.level_by_id(&key.level_id())?;
        let Some(info) = self.characteristics.by_characteristic(key.characteristic) else {
            warn!("Unknown characteristic {} of {}", key.characteristic.0, level.id);
            return None;
        };
        Some(CustomDifficulty {
            level,
            characteristic: info.serialized_name,
            difficulty: key.difficulty,
        })
    }

    /// How many levels the refresh has finished, and how many there are.
    pub fn progress(&self) -> LevelProgress {
        self.loader.progress()
    }

    /// [`Self::refresh`] with the running game's loader, for the C ABI. Without one, this
    /// waits for the first refresh of the next, which loads every level anyway.
    pub fn refresh_current(scope: Scope, done: OnDone) {
        // Locked before looking for the loader, so that the first refresh cannot
        // miss `done`.
        let mut early = EARLY.lock().expect("the early requests lock is never poisoned");
        let Some(songs) = Self::current() else {
            return early.push(done);
        };
        drop(early);
        songs.refresh(scope, done);
    }

    /// Tells the mods in [`EARLY`] how the first refresh ended, or that there is no loader
    /// to run it. Main thread.
    fn end_early_requests(outcome: Outcome) {
        // Not locked while they run, because they may request a refresh.
        let early = mem::take(&mut *EARLY.lock().expect("the early requests lock is never poisoned"));
        for done in early {
            done(outcome);
        }
    }

    pub(super) fn set_library(&self, library: Option<Arc<Library<CustomLevel>>>) {
        *self.library.write().expect("the library lock is never poisoned") = library;
    }
}
