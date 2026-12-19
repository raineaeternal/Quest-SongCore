//! What the modloader calls.

use std::fs;
use std::io::{self, ErrorKind};
use std::path::Path;
use std::sync::LazyLock;

use log::{info, warn};
use scotland2_rs::{ModInfo, scotland2_raw::CModInfo};

use crate::bridge::{sc_install, sc_install_ui};
use crate::config::{CONFIG, Config};
use crate::{hooks, loader, logging};

/// Keeps Android's gallery from showing covers.
const NO_MEDIA: &str = "/sdcard/ModData/com.beatgames.beatsaber/Mods/SongCore/.nomedia";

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

    // SAFETY: as above, and `sc_install` has run.
    unsafe { sc_install_ui() };
    info!("SongCore loaded and initialized.");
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

    let no_media = Path::new(NO_MEDIA);
    if !no_media.exists() {
        let parent = no_media.parent().expect("the file is in a folder");
        let created = fs::create_dir_all(parent).and_then(|()| fs::write(no_media, "\0"));
        warn("create", no_media, created);
    }
}
