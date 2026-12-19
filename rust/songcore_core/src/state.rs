//! `config.cpp` and `Cache.cpp`: the global config and song info cache.

use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, OnceLock};

use song_load_rs::cache::{CACHE_PATH, CachedSongData, SongInfoCache};
use song_load_rs::config::{Config, ConfigFile};
use songcore_il2cpp::{log_error, log_info};

static CONFIG: OnceLock<Mutex<ConfigFile>> = OnceLock::new();
static CACHE: OnceLock<SongInfoCache> = OnceLock::new();

fn config_file() -> MutexGuard<'static, ConfigFile> {
    CONFIG
        .get_or_init(|| Mutex::new(ConfigFile::new(PathBuf::new())))
        .lock()
        .unwrap()
}

/// Sets the config path. Called once from `setup`, before anything reads it.
pub fn init_config(path: impl Into<PathBuf>) {
    let _ = CONFIG.set(Mutex::new(ConfigFile::new(path)));
}

/// `LoadConfig`.
pub fn load_config() -> bool {
    config_file().load(|| log_error("Config json was invalid, overwriting with defaults"))
}

/// `SaveConfig`.
pub fn save_config() {
    let mut file = config_file();
    if let Err(error) = file.save() {
        log_error(&format!("Failed to save config: {error}"));
    }
}

pub fn config() -> Config {
    config_file().config.clone()
}

/// Changes the config, then saves it if `change` returns true.
pub fn update_config(change: impl FnOnce(&mut Config) -> bool) {
    let mut file = config_file();
    if change(&mut file.config) && let Err(error) = file.save() {
        log_error(&format!("Failed to save config: {error}"));
    }
}

pub fn cache() -> &'static SongInfoCache {
    CACHE.get_or_init(|| SongInfoCache::new(CACHE_PATH))
}

/// `GetCachedInfo`.
pub fn cached_info(level: &Path) -> Option<CachedSongData> {
    cache().get(level)
}

/// `SetCachedInfo`.
pub fn set_cached_info(level: &Path, data: CachedSongData) {
    cache().set(level, data);
}

/// `SaveSongInfoCache`.
pub fn save_cache() {
    if let Err(error) = cache().save() {
        log_error(&format!("Failed to save song info cache: {error}"));
    }
}

/// `LoadSongInfoCache`.
pub fn load_cache() -> bool {
    match cache().load() {
        Ok(found_everything) => {
            log_info("Loaded song info cache");
            found_everything
        }
        Err(Some(error)) => {
            log_error(&format!("Failed to parse song info cache: {error}"));
            false
        }
        Err(None) => false,
    }
}
