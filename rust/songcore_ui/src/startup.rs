//! What the modloader calls. `cpp/src/main.cpp` runs il2cpp, custom-types and
//! BSML first, then calls these.

use std::fs;
use std::io::{self, ErrorKind};
use std::path::Path;
use std::sync::LazyLock;

use log::{info, warn};
use scotland2_rs::{ModInfo, scotland2_raw::CModInfo};

use songcore_core::bridge::sc_install;
use songcore_core::config::{CONFIG, Config};
#[cfg(feature = "Zenject")]
use songcore_core::services;
use songcore_core::{assets, bridge, hooks, loader, logging, registry};

/// Called early while the game starts.
#[unsafe(no_mangle)]
pub extern "C" fn setup(info: &mut CModInfo) {
    // build.rs sets these.
    let (id, version) = (env!("SONGCORE_MOD_ID"), env!("SONGCORE_VERSION"));
    *info = ModInfo::new(id.to_owned(), version.to_owned(), 0).into_c();
    logging::init(id);
    LazyLock::force(&CONFIG);
    info!("Completed setup!");
}

/// Called once il2cpp is ready.
#[unsafe(no_mangle)]
pub extern "C" fn late_load() {
    // SAFETY: the modloader calls this once, after il2cpp has loaded.
    unsafe { sc_install() };
    hooks::install();

    loader::load_cache();
    prepare_folders(&CONFIG.read().expect("the config lock is never poisoned"));

    // The C++ service classes, then the characteristics that need the game's
    // collection, which the C++ LevelLoader passes on.
    #[cfg(feature = "Zenject")]
    services::install(env!("SONGCORE_MOD_ID"), env!("SONGCORE_VERSION"));
    register_default_characteristics();

    info!("SongCore loaded and initialized.");
}

/// The defaults `main.cpp` used to register through the C++ API.
fn register_default_characteristics() {
    // SAFETY: BSML is initialized, so its sprite helper works.
    let sprite =
        |bytes: &[u8]| unsafe { bridge::sc_sprite_from_array(bytes.as_ptr(), bytes.len()) };
    let missing = registry::CharacteristicInfo::create(
        sprite(assets::MISSING_CHAR),
        "Missing Characteristic",
        "Missing Characteristic",
        "MissingCharacteristic",
        "MissingCharacteristic",
        false,
        false,
        1000,
    );
    let lightshow = registry::CharacteristicInfo::create(
        sprite(assets::LIGHTSHOW),
        "Lightshow",
        "Lightshow",
        "Lightshow",
        "Lightshow",
        false,
        false,
        100,
    );
    let lawless = registry::CharacteristicInfo::create(
        sprite(assets::LAWLESS),
        "Lawless",
        "Lawless - Anything Goes",
        "Lawless",
        "Lawless",
        false,
        false,
        101,
    );
    registry::register_characteristic(missing);
    registry::register_characteristic(lightshow);
    registry::register_characteristic(lawless);
}

/// Logs what fails, because the mod can do without any of it.
fn prepare_folders(config: &Config) {
    let warn = |what: &str, path: &Path, result: io::Result<()>| {
        if let Err(error) = result {
            warn!("Cannot {what} {}: {error}", path.display());
        }
    };

    // Left over from the last launch.
    let unpacked = config.unpack_folder();
    let cleared = match fs::remove_dir_all(&unpacked) {
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(()),
        cleared => cleared,
    };
    warn("clear", &unpacked, cleared);

    for folder in [false, true].map(|wip| config.preferred_level_path(wip)) {
        warn("create", folder, fs::create_dir_all(folder));
    }
}
