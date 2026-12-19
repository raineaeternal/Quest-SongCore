//! The settings and the song info cache, `config.cpp` and `Cache.cpp` on `main`.

use std::io::ErrorKind;
use std::path::Path;
use std::sync::{LazyLock, RwLock};

use log::{error, info};
use song_load_rs::cache::{FileCache, SongCache};
use song_load_rs::config::Config;

/// beatsaber-hook's `get_config_path(MOD_ID)`.
const CONFIG_FILE: &str = "/sdcard/ModData/com.beatgames.beatsaber/Configs/SongCore.json";
const CACHE_FILE: &str = "/sdcard/ModData/com.beatgames.beatsaber/Mods/SongCore/CachedSongData.json";

/// Read from the file on first use.
static CONFIG: LazyLock<RwLock<Config>> = LazyLock::new(|| RwLock::new(load_config_file()));

pub static CACHE: LazyLock<RwLock<FileCache>> = LazyLock::new(|| RwLock::new(FileCache::new(CACHE_FILE)));

/// Uses the defaults for missing settings, and adds them to the file. A file
/// that cannot be read is left as it is until the next save.
fn load_config_file() -> Config {
    info!("Loading Config...");
    let file = Path::new(CONFIG_FILE);
    match Config::load(file) {
        Ok(config) => {
            if let Err(error) = config.save(file) {
                error!("Cannot save {}: {error}", file.display());
            }
            config
        }
        Err(error) => {
            error!("Cannot load {}, using the defaults: {error}", file.display());
            Config::default()
        }
    }
}

/// Reads the settings now, rather than on first use.
pub fn load_config() {
    LazyLock::force(&CONFIG);
}

/// A copy, so that no lock is held while it is used.
pub fn config() -> Config {
    CONFIG.read().expect("the config lock is never poisoned").clone()
}

/// Changes the settings, then saves them if `change` returns true.
pub fn update_config(change: impl FnOnce(&mut Config) -> bool) {
    let mut config = CONFIG.write().expect("the config lock is never poisoned");
    if change(&mut config) && let Err(error) = config.save(Path::new(CONFIG_FILE)) {
        error!("Failed to save config: {error}");
    }
}

/// Reads the song info cache, or starts a new file if it is missing or damaged.
pub fn load_cache() {
    let loaded = CACHE
        .write()
        .expect("the cache lock is never poisoned")
        .reload_cache();
    match &loaded {
        Ok(_) => info!("Loaded song info cache"),
        Err(error) if error.kind() == ErrorKind::NotFound => {}
        Err(error) => error!("Failed to parse song info cache: {error}"),
    }
    if !loaded.unwrap_or(false) {
        save_cache();
    }
}

pub fn save_cache() {
    let cache = CACHE.read().expect("the cache lock is never poisoned");
    if let Err(error) = cache.save_cache() {
        error!("Failed to save song info cache: {error}");
    }
}
