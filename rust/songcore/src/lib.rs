//! The entry points `cpp/src/main.cpp` calls.

mod api;
mod hooks;
mod services;

use std::ffi::{CStr, c_char};
use std::path::Path;

// Keeps the hashing and audio C ABI in the static library.
pub use song_load_rs;

use quest_hook::libil2cpp::Gc;
use songcore_core::registry::{self, CharacteristicInfo};
use songcore_core::{assets, songs, state};
use songcore_il2cpp::{bsml, log_info};

const NO_MEDIA: &str = "/sdcard/ModData/com.beatgames.beatsaber/Mods/SongCore/.nomedia";

/// `setup`. `config_path` is beatsaber-hook's `get_config_path(MOD_ID)`.
///
/// # Safety
/// `config_path` is null or a null-terminated string.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn songcore_rs_setup(config_path: *const c_char) {
    if !config_path.is_null() {
        let path = unsafe { CStr::from_ptr(config_path) }.to_string_lossy().into_owned();
        state::init_config(path);
    }
    load_config();
}

/// `late_load`, after il2cpp, custom-types and BSML are ready.
#[unsafe(no_mangle)]
pub extern "C" fn songcore_rs_late_load() {
    if !load_config() {
        state::save_config();
    }

    hooks::install();

    if !state::load_cache() {
        state::save_cache();
    }

    ensure_no_media();

    let level_path = songs::preferred_level_path();
    let wip_level_path = songs::preferred_wip_level_path();
    if !level_path.as_os_str().is_empty() && !level_path.exists() {
        let _ = std::fs::create_dir_all(&level_path);
    }
    // `create_directory`, as the C++ did.
    if !wip_level_path.as_os_str().is_empty() && !wip_level_path.exists() {
        let _ = std::fs::create_dir(&wip_level_path);
    }

    services::install();

    register_default_characteristics();

    log_info("SongCore loaded and initialized.");
}

fn load_config() -> bool {
    log_info("Loading Config...");
    state::load_config()
}

fn register_default_characteristics() {
    let sprite = |bytes: &[u8]| Gc::new(bsml::sprite_from_array(bytes).0.cast());
    let missing = CharacteristicInfo::create(
        sprite(assets::MISSING_CHAR),
        "Missing Characteristic",
        "Missing Characteristic",
        "MissingCharacteristic",
        "MissingCharacteristic",
        false,
        false,
        1000,
    );
    let lightshow = CharacteristicInfo::create(
        sprite(assets::LIGHTSHOW),
        "Lightshow",
        "Lightshow",
        "Lightshow",
        "Lightshow",
        false,
        false,
        100,
    );
    let lawless = CharacteristicInfo::create(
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

/// Keeps gallery apps out of SongCore's covers and icons.
fn ensure_no_media() {
    let path = Path::new(NO_MEDIA);
    if !path.exists() {
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let _ = std::fs::write(path, [0u8]);
    }
}
