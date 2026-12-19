//! SongCore's settings. `songcore_core::state` holds the loaded copy.

use std::fs;
use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

pub const LEVEL_PATH: &str = "/sdcard/ModData/com.beatgames.beatsaber/Mods/SongCore/CustomLevels";
pub const WIP_LEVEL_PATH: &str =
    "/sdcard/ModData/com.beatgames.beatsaber/Mods/SongCore/CustomWIPLevels";

/// The keys are those the C++ config used, so existing files still load.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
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
                LEVEL_PATH.into(),
                "/sdcard/ModData/com.beatgames.beatsaber/Mods/SongLoader/CustomLevels".into(),
            ],
            root_custom_wip_level_paths: vec![
                WIP_LEVEL_PATH.into(),
                "/sdcard/ModData/com.beatgames.beatsaber/Mods/SongLoader/CustomWIPLevels".into(),
            ],
            // The game's own cache folder. `std::env::temp_dir` can be
            // `/data/local/tmp`, which apps cannot write to.
            temporary_folder: "/data/data/com.beatgames.beatsaber/cache".into(),
        }
    }
}

impl Config {
    /// Reads `file`, with the defaults for missing settings. `Err` if it is not
    /// valid or a setting has the wrong type. A missing file is not an error.
    pub fn load(file: &Path) -> io::Result<Self> {
        match fs::read_to_string(file) {
            Ok(text) => serde_json::from_str(&text).map_err(io::Error::from),
            Err(error) if error.kind() == ErrorKind::NotFound => Ok(Self::default()),
            Err(error) => Err(error),
        }
    }

    /// Writes every setting to `file`.
    pub fn save(&self, file: &Path) -> io::Result<()> {
        serde_json::to_string_pretty(self)
            .map_err(io::Error::from)
            .and_then(|text| fs::write(file, text))
    }

    /// The folders to load levels from, either the WIP ones or the others.
    pub fn level_paths(&self, wip: bool) -> &[PathBuf] {
        if wip {
            &self.root_custom_wip_level_paths
        } else {
            &self.root_custom_level_paths
        }
    }

    fn level_paths_mut(&mut self, wip: bool) -> &mut Vec<PathBuf> {
        if wip {
            &mut self.root_custom_wip_level_paths
        } else {
            &mut self.root_custom_level_paths
        }
    }

    /// Returns false if the folder is already there. Does not save.
    pub fn add_level_path(&mut self, path: &Path, wip: bool) -> bool {
        let paths = self.level_paths_mut(wip);
        let is_new = !paths.iter().any(|other| other == path);
        if is_new {
            paths.push(path.to_owned());
        }
        is_new
    }

    /// Returns false if the folder is not there. Does not save.
    pub fn remove_level_path(&mut self, path: &Path, wip: bool) -> bool {
        let paths = self.level_paths_mut(wip);
        let index = paths.iter().position(|other| other == path);
        index.map(|index| paths.remove(index)).is_some()
    }

    /// Where new levels go.
    pub fn preferred_level_path(&self, wip: bool) -> &Path {
        let default = if wip { WIP_LEVEL_PATH } else { LEVEL_PATH };
        self.level_paths(wip)
            .first()
            .map_or(Path::new(default), PathBuf::as_path)
    }

    /// Temporary copies of zipped levels. All of it is deleted at startup, so it
    /// must never be `temporary_folder` itself, which may hold other files.
    pub fn unpack_folder(&self) -> PathBuf {
        self.temporary_folder.join("SongCore/Unpacked")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip() {
        let config = Config {
            disable_one_saber_override: true,
            root_custom_level_paths: vec!["/a".into()],
            ..Config::default()
        };
        let json = serde_json::to_string_pretty(&config).unwrap();
        assert!(json.starts_with("{\n  \"customSongNoteColors\": true,\n"));
        assert_eq!(serde_json::from_str::<Config>(&json).unwrap(), config);
    }

    #[test]
    fn missing_keys_keep_defaults() {
        let read: Config = serde_json::from_str(r#"{"customSongNoteColors": false}"#).unwrap();
        assert!(!read.custom_song_note_colors);
        assert_eq!(read.root_custom_level_paths, Config::default().root_custom_level_paths);
    }

    #[test]
    fn a_wrong_type_is_an_error() {
        assert!(serde_json::from_str::<Config>(r#"{"customSongNoteColors": 1}"#).is_err());
    }
}
