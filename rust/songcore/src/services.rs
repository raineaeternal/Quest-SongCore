//! The Zenject services `main.cpp` bound on `main`, one class per location.
//! Each runs its parts in the order the C++ bound them, since Zenject
//! constructs, initializes and ticks in binding order.

use std::ffi::{CStr, c_void};
use std::sync::OnceLock;

use bs_cordl::GlobalNamespace::{GameplayCoreSceneSetupData, StandardLevelDetailViewController};
use quest_hook::libil2cpp::Gc;
use songcore_core::loader::LevelLoader;
use songcore_core::songs::{self, SongLoader};
use songcore_core::state::config;
use songcore_core::types::BeatmapKey;
use songcore_core::util::Any;
use songcore_core::{characteristics, level_select};
use songcore_il2cpp::class::{ClassSpec, MethodSpec, Registration, invoke_void, invoke_void_object, register_now};
use songcore_il2cpp::zenject::{self, Location};
use log::{error, info};
use songcore_il2cpp::{Class, Object, class, get_object, method, set_object};
use songcore_ui::{colors, delete_button, icons, navigation, play_buttons, progress, refresh, requirements};

use crate::overrides;

const CONTAINER: &CStr = c"_container";

struct Service {
    name: &'static CStr,
    constructor: extern "C" fn(Object, Object),
    initialize: extern "C" fn(Object),
    tick: Option<extern "C" fn(Object)>,
    dispose: extern "C" fn(Object),
}

fn register(service: &Service) -> Registration {
    let container = class(c"Zenject", c"DiContainer");
    let initializable = class(c"Zenject", c"IInitializable");
    let tickable = class(c"Zenject", c"ITickable");
    let disposable = class(c"System", c"IDisposable");
    let params = [container];

    let overriding = |name: &'static CStr, pointer: extern "C" fn(Object), interface: Class| MethodSpec {
        overrides: method(interface, name, 0),
        ..MethodSpec::new(name, pointer as *const c_void, invoke_void, &[])
    };

    let mut interfaces = vec![initializable, disposable];
    let mut methods = vec![
        MethodSpec {
            constructor: true,
            ..MethodSpec::new(c".ctor", service.constructor as *const c_void, invoke_void_object, &params)
        },
        overriding(c"Initialize", service.initialize, initializable),
        overriding(c"Dispose", service.dispose, disposable),
    ];
    if let Some(tick) = service.tick {
        interfaces.push(tickable);
        methods.push(overriding(c"Tick", tick, tickable));
    }

    let spec = ClassSpec {
        namespace: c"SongCore",
        name: service.name,
        interfaces: &interfaces,
        fields: &[(CONTAINER, container)],
        methods: &methods,
    };
    // SAFETY: each pointer is an `extern "C"` function of the shape its
    // invoker unpacks.
    unsafe { register_now(&spec) }
}

static APP: OnceLock<Registration> = OnceLock::new();
static MENU: OnceLock<Registration> = OnceLock::new();
static GAME_CORE: OnceLock<Registration> = OnceLock::new();

/// Registers the classes and binds them at their locations.
pub fn install() {
    APP.get_or_init(|| {
        register(&Service {
            name: c"AppService",
            constructor: app_constructor,
            initialize: app_initialize,
            tick: None,
            dispose: app_dispose,
        })
    });
    MENU.get_or_init(|| {
        register(&Service {
            name: c"MenuService",
            constructor: store_container,
            initialize: menu_initialize,
            tick: Some(menu_tick),
            dispose: menu_dispose,
        })
    });
    GAME_CORE.get_or_init(|| {
        register(&Service {
            name: c"GameCoreService",
            constructor: game_core_constructor,
            initialize: nothing,
            tick: None,
            dispose: game_core_dispose,
        })
    });

    zenject::install(Location::App, |container| {
        info!("Installing RSL to location App from SongCore");
        bind(container, &APP);
    });
    zenject::install(Location::Menu, |container| bind(container, &MENU));
    zenject::install(Location::GameCore, |container| bind(container, &GAME_CORE));
}

fn bind(container: Object, registration: &OnceLock<Registration>) {
    match registration.get().map(|registration| registration.class()) {
        Some(class) if !class.is_null() => zenject::bind(container, class),
        _ => error!("A SongCore service was not registered; Zenject cannot bind it"),
    }
}

fn gc<T>(object: Object) -> Gc<T> {
    Gc::new(object.0.cast())
}

fn resolve<T>(this: Object, name: &CStr) -> Gc<T> {
    let container = get_object(this, CONTAINER);
    if container.is_null() {
        return Gc::null();
    }
    let resolved = zenject::try_resolve(container, class(c"", name));
    if resolved.is_null() {
        error!("Could not resolve {}", name.to_string_lossy());
    }
    gc(resolved)
}

extern "C" fn store_container(this: Object, container: Object) {
    set_object(this, CONTAINER, container);
}

extern "C" fn nothing(_: Object) {}

// App: Capabilities, Characteristics, PlayButtonInteractable, LevelLoader,
// RuntimeSongLoader and IconCache. Capabilities and the play button
// registry are module state, so they need no service.

extern "C" fn app_constructor(this: Object, container: Object) {
    store_container(this, container);
    // IconCache builds its dictionary in its ctor.
    icons::initialize();
}

extern "C" fn app_initialize(this: Object) {
    characteristics::initialize(
        resolve(this, c"BeatmapCharacteristicCollection"),
        resolve(this, c"AppStaticSettingsSO"),
    );
    let Some(loader) = LevelLoader::new(resolve(this, c"SpriteAsyncLoader"), resolve(this, c"EnvironmentsListModel"))
    else {
        error!("LevelLoader could not start");
        return;
    };
    SongLoader::initialize(loader, resolve(this, c"BeatmapLevelsModel"));
}

extern "C" fn app_dispose(_: Object) {
    characteristics::dispose();
    SongLoader::dispose();
    icons::dispose();
}

// Menu: NavigationControllerUpdater, PlayButtonsUpdater,
// RequirementsListManager, ColorsOptions, ProgressBar, DeleteLevelButton,
// RefreshSongButton and LevelSelect.

extern "C" fn menu_initialize(this: Object) {
    let detail: Gc<Any> = resolve(this, c"StandardLevelDetailViewController");
    navigation::initialize(
        resolve(this, c"BeatmapLevelsModel"),
        resolve(this, c"LevelFilteringNavigationController"),
        resolve(this, c"LevelCollectionNavigationController"),
        resolve(this, c"LevelCollectionViewController"),
    );
    play_buttons::initialize(detail);
    requirements::initialize(detail);
    colors::initialize(detail);
    progress::initialize(resolve(this, c"GameScenesManager"));
    delete_button::initialize(detail);
    refresh::initialize();
    level_select::initialize(songcore_core::util::cast::<_, StandardLevelDetailViewController>(detail));
}

extern "C" fn menu_tick(_: Object) {
    progress::tick();
    delete_button::tick();
}

extern "C" fn menu_dispose(_: Object) {
    navigation::dispose();
    play_buttons::dispose();
    requirements::dispose();
    colors::dispose();
    progress::dispose();
    delete_button::dispose();
    refresh::dispose();
    level_select::dispose();
}

// GameCore: RotationSpawnLinesOverride and OneSaberOverride, which do their
// work in their ctors.

extern "C" fn game_core_constructor(this: Object, container: Object) {
    store_container(this, container);
    rotation_spawn_lines_override(container);
    one_saber_override(container);
}

/// The scene's custom level and its key, if the level is custom.
fn custom_scene_level(container: Object) -> Option<(songs::Level, BeatmapKey)> {
    let setup: Gc<GameplayCoreSceneSetupData> =
        gc(zenject::try_resolve(container, class(c"", c"GameplayCoreSceneSetupData")));
    let setup = setup.as_ref()?;
    let level = songs::level_by_object(setup.beatmapLevel)?;
    // SAFETY: the mirror has the game struct's layout.
    let key = unsafe { *std::ptr::from_ref(&setup.beatmapKey).cast::<BeatmapKey>() };
    Some((level, key))
}

fn rotation_spawn_lines_override(container: Object) {
    let Some((level, key)) = custom_scene_level(container) else {
        overrides::set_note_spawn_lines(false, true);
        return;
    };
    let show = level
        .difficulty_details(&key)
        .and_then(|details| details.show_rotation_note_spawn_lines);
    overrides::set_note_spawn_lines(true, show.unwrap_or(true));
}

fn one_saber_override(container: Object) {
    overrides::set_one_saber(false, false);
    if config().disable_one_saber_override {
        return;
    }
    let Some((level, key)) = custom_scene_level(container) else {
        return;
    };
    if let Some(one_saber) = level.difficulty_details(&key).and_then(|details| details.one_saber) {
        overrides::set_one_saber(true, one_saber);
    }
}

extern "C" fn game_core_dispose(_: Object) {
    overrides::set_note_spawn_lines(false, true);
    overrides::set_one_saber(false, false);
}
