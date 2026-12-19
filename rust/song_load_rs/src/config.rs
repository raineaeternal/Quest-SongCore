//! Port of `src/config.cpp` on `main`.

use std::path::{Path, PathBuf};

use serde::Serialize;
use serde_json::{Map, Value};

pub const SONGCORE_DATA: &str = "/sdcard/ModData/com.beatgames.beatsaber/Mods/SongCore";
pub const DEFAULT_LEVEL_PATH: &str =
    "/sdcard/ModData/com.beatgames.beatsaber/Mods/SongCore/CustomLevels";
pub const DEFAULT_WIP_LEVEL_PATH: &str =
    "/sdcard/ModData/com.beatgames.beatsaber/Mods/SongCore/CustomWIPLevels";

#[derive(Clone, Debug, PartialEq)]
pub struct Config {
    pub custom_song_note_colors: bool,
    pub custom_song_obstacle_colors: bool,
    pub custom_song_environment_colors: bool,
    pub disable_one_saber_override: bool,
    pub dont_show_songloader_warning_again: bool,
    pub root_custom_level_paths: Vec<PathBuf>,
    pub root_custom_wip_level_paths: Vec<PathBuf>,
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
                DEFAULT_LEVEL_PATH.into(),
                "/sdcard/ModData/com.beatgames.beatsaber/Mods/SongLoader/CustomLevels".into(),
            ],
            root_custom_wip_level_paths: vec![
                DEFAULT_WIP_LEVEL_PATH.into(),
                "/sdcard/ModData/com.beatgames.beatsaber/Mods/SongLoader/CustomWIPLevels".into(),
            ],
        }
    }
}

/// The file layout `SaveConfig` writes, in its key order.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Stored {
    custom_song_note_colors: bool,
    custom_song_obstacle_colors: bool,
    custom_song_environment_colors: bool,
    disable_one_saber_override: bool,
    dont_show_songloader_warning_again: bool,
    #[serde(rename = "RootCustomLevelPaths")]
    root_custom_level_paths: Vec<String>,
    #[serde(rename = "RootCustomWIPLevelPaths")]
    root_custom_wip_level_paths: Vec<String>,
}

fn path_strings(paths: &[PathBuf]) -> Vec<String> {
    paths
        .iter()
        .map(|path| path.to_string_lossy().into_owned())
        .collect()
}

impl Config {
    /// The pretty printed JSON `SaveConfig` writes.
    pub fn to_json(&self) -> String {
        let stored = Stored {
            custom_song_note_colors: self.custom_song_note_colors,
            custom_song_obstacle_colors: self.custom_song_obstacle_colors,
            custom_song_environment_colors: self.custom_song_environment_colors,
            disable_one_saber_override: self.disable_one_saber_override,
            dont_show_songloader_warning_again: self.dont_show_songloader_warning_again,
            root_custom_level_paths: path_strings(&self.root_custom_level_paths),
            root_custom_wip_level_paths: path_strings(&self.root_custom_wip_level_paths),
        };
        let mut out = Vec::new();
        let formatter = serde_json::ser::PrettyFormatter::with_indent(b"    ");
        let mut serializer = serde_json::Serializer::with_formatter(&mut out, formatter);
        stored
            .serialize(&mut serializer)
            .expect("config serializes");
        String::from_utf8(out).expect("serde_json writes UTF-8")
    }

    /// The reading half of `LoadConfig`. Keeps the current value of every key
    /// that is missing or has the wrong type, and returns whether none were.
    pub fn read(&mut self, doc: &Map<String, Value>) -> bool {
        let mut found_everything = true;
        let mut flag = |name: &str, value: &mut bool| match doc.get(name).and_then(Value::as_bool) {
            Some(read) => *value = read,
            None => found_everything = false,
        };
        flag("customSongNoteColors", &mut self.custom_song_note_colors);
        flag("customSongObstacleColors", &mut self.custom_song_obstacle_colors);
        flag("customSongEnvironmentColors", &mut self.custom_song_environment_colors);
        flag("disableOneSaberOverride", &mut self.disable_one_saber_override);
        flag(
            "dontShowSongloaderWarningAgain",
            &mut self.dont_show_songloader_warning_again,
        );

        let mut paths = |name: &str, value: &mut Vec<PathBuf>| match doc.get(name).and_then(Value::as_array) {
            Some(array) => {
                *value = array
                    .iter()
                    .map(|path| PathBuf::from(path.as_str().unwrap_or_default()))
                    .collect();
            }
            None => found_everything = false,
        };
        paths("RootCustomLevelPaths", &mut self.root_custom_level_paths);
        paths("RootCustomWIPLevelPaths", &mut self.root_custom_wip_level_paths);

        found_everything
    }

    /// `GetPreferredCustomLevelPath`.
    pub fn preferred_level_path(&self) -> PathBuf {
        self.root_custom_level_paths
            .first()
            .cloned()
            .unwrap_or_else(|| DEFAULT_LEVEL_PATH.into())
    }

    /// `GetPreferredCustomWIPLevelPath`.
    pub fn preferred_wip_level_path(&self) -> PathBuf {
        self.root_custom_wip_level_paths
            .first()
            .cloned()
            .unwrap_or_else(|| DEFAULT_WIP_LEVEL_PATH.into())
    }
}

/// The config file and the document `LoadConfig` reads keys from. As in C++,
/// the file is read once; later loads reread the document.
pub struct ConfigFile {
    path: PathBuf,
    doc: Option<Map<String, Value>>,
    pub config: Config,
}

impl ConfigFile {
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self {
            path: path.into(),
            doc: None,
            config: Config::default(),
        }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// `LoadConfig`. `invalid` runs when the file is not a JSON object.
    pub fn load(&mut self, invalid: impl FnOnce()) -> bool {
        let doc = self.doc.get_or_insert_with(|| {
            if !self.path.exists() {
                let _ = std::fs::write(&self.path, "{}");
                return Map::new();
            }
            let text = std::fs::read_to_string(&self.path).unwrap_or_default();
            match serde_json::from_str::<Value>(&text) {
                Ok(Value::Object(map)) => map,
                _ => {
                    invalid();
                    Map::new()
                }
            }
        });
        self.config.read(doc)
    }

    /// `SaveConfig`.
    pub fn save(&mut self) -> std::io::Result<()> {
        let json = self.config.to_json();
        if let Ok(Value::Object(map)) = serde_json::from_str(&json) {
            self.doc = Some(map);
        }
        std::fs::write(&self.path, json)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip() {
        let mut config = Config::default();
        config.disable_one_saber_override = true;
        config.root_custom_level_paths = vec!["/a".into()];
        let json = config.to_json();
        assert!(json.starts_with("{\n    \"customSongNoteColors\": true,\n"));
        assert!(json.contains("\"RootCustomLevelPaths\": [\n        \"/a\"\n    ],"));

        let Value::Object(doc) = serde_json::from_str(&json).unwrap() else {
            panic!("not an object");
        };
        let mut read = Config::default();
        assert!(read.read(&doc));
        assert_eq!(read, config);
    }

    #[test]
    fn missing_keys_keep_defaults() {
        let Value::Object(doc) = serde_json::from_str(r#"{"customSongNoteColors": false}"#).unwrap()
        else {
            panic!("not an object");
        };
        let mut read = Config::default();
        assert!(!read.read(&doc));
        assert!(!read.custom_song_note_colors);
        assert_eq!(read.root_custom_level_paths, Config::default().root_custom_level_paths);
    }
}
