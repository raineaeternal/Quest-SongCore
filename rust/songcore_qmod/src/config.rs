//! SongCore's settings. C++ gets and changes them through `ffi`.

use std::fs;
use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};
use std::sync::{LazyLock, RwLock};

use serde::{Deserialize, Serialize};

use crate::bridge::log_error;

const CONFIG_FILE: &str = "/sdcard/ModData/com.beatgames.beatsaber/Configs/SongCore.json";

/// Read from the file on first use.
pub static CONFIG: LazyLock<RwLock<Config>> =
    LazyLock::new(|| RwLock::new(Config::load(Path::new(CONFIG_FILE))));

// TODO: Use these settings from Rust. Apart from `temporary_folder`, only C++
// code does, through its own copy in `config.hpp`. Remove that copy once the
// code using it is ported.
/// The keys are those the C++ config used, so existing files still load.
#[derive(Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Config {
    /// Whether to apply note colors from difficulties.
    pub custom_song_note_colors: bool,
    /// Whether to apply obstacle colors from difficulties.
    pub custom_song_obstacle_colors: bool,
    /// Whether to apply environment colors from difficulties.
    pub custom_song_environment_colors: bool,
    /// Whether to ignore a difficulty's saber count override.
    pub disable_one_saber_override: bool,
    pub dont_show_songloader_warning_again: bool,
    /// Folders to load songs from. New ones go in the first.
    #[serde(rename = "RootCustomLevelPaths")]
    pub root_custom_level_paths: Vec<PathBuf>,
    #[serde(rename = "RootCustomWIPLevelPaths")]
    pub root_custom_wip_level_paths: Vec<PathBuf>,
    /// Where temporary files go, in a `SongCore` folder of their own.
    pub temporary_folder: PathBuf,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            custom_song_note_colors: true,
            custom_song_obstacle_colors: true,
            custom_song_environment_colors: true,
            disable_one_saber_override: false,
            dont_show_songloader_warning_again: false,
            root_custom_level_paths: vec![
                "/sdcard/ModData/com.beatgames.beatsaber/Mods/SongCore/CustomLevels".into(),
                "/sdcard/ModData/com.beatgames.beatsaber/Mods/SongLoader/CustomLevels".into(),
            ],
            root_custom_wip_level_paths: vec![
                "/sdcard/ModData/com.beatgames.beatsaber/Mods/SongCore/CustomWIPLevels".into(),
                "/sdcard/ModData/com.beatgames.beatsaber/Mods/SongLoader/CustomWIPLevels".into(),
            ],
            // The game's own cache folder. `std::env::temp_dir` can be
            // `/data/local/tmp`, which apps cannot write to.
            temporary_folder: "/data/data/com.beatgames.beatsaber/cache".into(),
        }
    }
}

impl Config {
    /// Uses the defaults for missing settings, and adds them to the file. An
    /// unreadable file is left as it is until the next save.
    fn load(file: &Path) -> Self {
        let config = match fs::read_to_string(file) {
            Ok(text) => serde_json::from_str(&text).map_err(io::Error::from),
            Err(error) if error.kind() == ErrorKind::NotFound => Ok(Self::default()),
            Err(error) => Err(error),
        };
        match config {
            Ok(config) => {
                config.save_to(file);
                config
            }
            Err(error) => {
                log_error(&format!(
                    "Cannot load {}, using the defaults: {error}",
                    file.display()
                ));
                Self::default()
            }
        }
    }

    /// Logs an error if it fails.
    pub fn save(&self) {
        self.save_to(Path::new(CONFIG_FILE));
    }

    fn save_to(&self, file: &Path) {
        let saved = serde_json::to_string_pretty(self)
            .map_err(io::Error::from)
            .and_then(|text| fs::write(file, text));
        if let Err(error) = saved {
            log_error(&format!("Cannot save {}: {error}", file.display()));
        }
    }

    /// Temporary copies of zipped levels. All of it is deleted at startup, so it
    /// must never be `temporary_folder` itself, which may hold other files.
    pub fn unpack_folder(&self) -> PathBuf {
        self.temporary_folder.join("SongCore/Unpacked")
    }
}
