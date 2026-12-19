//! What the modloader calls.

use std::fs;
use std::io;
use std::path::Path;

use log::{info, warn};
use quest_hook::libil2cpp::Gc;
use scotland2_rs::{ModInfo, scotland2_raw::CModInfo};
use songcore_core::registry::{self, CharacteristicInfo};
use songcore_core::{assets, songs, state};
use songcore_il2cpp::{bsml, ffi::sc_install};

use crate::{hooks, logging, services};

/// beatsaber-hook's `get_config_path(MOD_ID)`.
const CONFIG_FILE: &str = "/sdcard/ModData/com.beatgames.beatsaber/Configs/SongCore.json";
/// Keeps Android's gallery from showing covers.
const NO_MEDIA: &str = "/sdcard/ModData/com.beatgames.beatsaber/Mods/SongCore/.nomedia";

/// Called early while the game starts.
#[unsafe(no_mangle)]
pub extern "C" fn setup(info: &mut CModInfo) {
    // build.rs sets these.
    let (id, version) = (env!("SONGCORE_MOD_ID"), env!("SONGCORE_VERSION"));
    *info = ModInfo::new(id.to_owned(), version.to_owned(), 0).into_c();
    logging::init(id);
    state::init_config(CONFIG_FILE);
    load_config();
    info!("Completed setup!");
}

/// Called once il2cpp is ready.
#[unsafe(no_mangle)]
pub extern "C" fn late_load() {
    // SAFETY: the modloader calls this once, after il2cpp has loaded.
    unsafe { sc_install() };

    if !load_config() {
        state::save_config();
    }

    hooks::install();

    if !state::load_cache() {
        state::save_cache();
    }

    prepare_folders();
    services::install();
    register_default_characteristics();

    info!("SongCore loaded and initialized.");
}

fn load_config() -> bool {
    info!("Loading Config...");
    state::load_config()
}

/// Logs what fails, because the mod can do without any of it.
fn prepare_folders() {
    let warn = |what: &str, path: &Path, result: io::Result<()>| {
        if let Err(error) = result {
            warn!("Cannot {what} {}: {error}", path.display());
        }
    };

    let no_media = Path::new(NO_MEDIA);
    if !no_media.exists() {
        let parent = no_media.parent().expect("the file is in a folder");
        let created = fs::create_dir_all(parent).and_then(|()| fs::write(no_media, "\0"));
        warn("create", no_media, created);
    }

    let levels = songs::preferred_level_path();
    if !levels.as_os_str().is_empty() && !levels.exists() {
        warn("create", &levels, fs::create_dir_all(&levels));
    }
    // Not recursive, as the C++ did.
    let wip = songs::preferred_wip_level_path();
    if !wip.as_os_str().is_empty() && !wip.exists() {
        warn("create", &wip, fs::create_dir(&wip));
    }
}

fn register_default_characteristics() {
    let sprite = |bytes: &[u8]| Gc::new(bsml::sprite_from_array(bytes).0.cast());
    let characteristics = [
        (assets::MISSING_CHAR, "Missing Characteristic", "Missing Characteristic", "MissingCharacteristic", 1000),
        (assets::LIGHTSHOW, "Lightshow", "Lightshow", "Lightshow", 100),
        (assets::LAWLESS, "Lawless", "Lawless - Anything Goes", "Lawless", 101),
    ];
    for (icon, name, hint, serialized, sort) in characteristics {
        let info = CharacteristicInfo::create(sprite(icon), name, hint, serialized, serialized, false, false, sort);
        registry::register_characteristic(info);
    }
}
