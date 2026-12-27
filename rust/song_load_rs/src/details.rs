//! Port of `CustomSaveDataInfo` in `src/CustomJSONData.cpp` on `main`: the
//! parts of an Info.dat's custom data that SongCore itself reads.
//!
//! rapidjson's `Get<std::u16string>` on a value that is not a string is
//! undefined behaviour in C++; here such a value counts as absent.

use std::collections::HashMap;
use std::path::PathBuf;

use serde_json::Value;

/// A `BeatmapDifficulty` value.
pub type Difficulty = i32;
pub const EASY: Difficulty = 0;
pub const NORMAL: Difficulty = 1;
pub const HARD: Difficulty = 2;
pub const EXPERT: Difficulty = 3;
pub const EXPERT_PLUS: Difficulty = 4;

/// `ParseDiff`: an unknown name is Easy.
pub fn parse_difficulty(name: &str) -> Difficulty {
    match name {
        "Normal" => NORMAL,
        "Hard" => HARD,
        "Expert" => EXPERT,
        "ExpertPlus" => EXPERT_PLUS,
        _ => EASY,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SaveDataVersion {
    V3,
    V4,
}

/// `UnityEngine.Color`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Color {
    pub r: f32,
    pub g: f32,
    pub b: f32,
    pub a: f32,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct CustomColors {
    pub color_left: Option<Color>,
    pub color_right: Option<Color>,
    pub env_color_right: Option<Color>,
    pub env_color_left: Option<Color>,
    pub env_color_white: Option<Color>,
    pub env_color_left_boost: Option<Color>,
    pub env_color_right_boost: Option<Color>,
    pub env_color_white_boost: Option<Color>,
    pub obstacle_color: Option<Color>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct DifficultyDetails {
    pub characteristic_name: String,
    /// Only V3 sets this; V4 leaves it Easy, as C++ does.
    pub difficulty: Difficulty,
    pub requirements: Vec<String>,
    pub suggestions: Vec<String>,
    pub warnings: Vec<String>,
    pub information: Vec<String>,
    pub custom_diff_label: Option<String>,
    pub environment_type: Option<String>,
    pub one_saber: Option<bool>,
    pub custom_colors: Option<CustomColors>,
    pub show_rotation_note_spawn_lines: Option<bool>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct CharacteristicDetails {
    pub difficulties: HashMap<Difficulty, DifficultyDetails>,
    pub characteristic_name: String,
    pub characteristic_label: Option<String>,
    pub characteristic_icon_image_file_name: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Contributor {
    pub name: String,
    pub role: String,
    pub icon_path: PathBuf,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct LevelDetails {
    pub characteristics: HashMap<String, CharacteristicDetails>,
    pub contributors: Vec<Contributor>,
}

impl LevelDetails {
    pub fn characteristic(&self, name: &str) -> Option<&CharacteristicDetails> {
        self.characteristics.get(name)
    }

    pub fn difficulty(&self, characteristic: &str, difficulty: Difficulty) -> Option<&DifficultyDetails> {
        self.characteristic(characteristic)?.difficulties.get(&difficulty)
    }
}

/// `CustomSaveDataInfo::ParseLevelDetails`. `None` where C++ fails to parse.
pub fn parse(doc: &Value, version: SaveDataVersion) -> Option<LevelDetails> {
    let doc = doc.as_object()?;
    let mut details = LevelDetails::default();
    let parsed = match version {
        SaveDataVersion::V3 => details.deserialize_v3(doc),
        SaveDataVersion::V4 => details.deserialize_v4(doc),
    };
    parsed.then_some(details)
}

type Object = serde_json::Map<String, Value>;

fn string(object: &Object, key: &str) -> Option<String> {
    object.get(key).and_then(Value::as_str).map(str::to_owned)
}

fn member_string(value: &Value, key: &str) -> String {
    value
        .as_object()
        .and_then(|object| string(object, key))
        .unwrap_or_default()
}

fn strings_into(custom_data: &Object, key: &str, out: &mut Vec<String>) {
    let Some(array) = custom_data.get(key).and_then(Value::as_array) else {
        return;
    };
    out.extend(array.iter().filter_map(Value::as_str).map(str::to_owned));
}

fn color(value: &Object) -> Color {
    let channel = |key: &str| value.get(key).and_then(Value::as_f64).map_or(1.0, |v| v as f32);
    Color {
        r: channel("r"),
        g: channel("g"),
        b: channel("b"),
        a: channel("a"),
    }
}

impl CustomColors {
    /// Returns whether any color was present.
    fn deserialize(&mut self, value: &Object, prefix: &str) -> bool {
        let mut found_anything = false;
        let mut read = |name: &str, slot: &mut Option<Color>| {
            if let Some(object) = value.get(&format!("{prefix}{name}")).and_then(Value::as_object) {
                *slot = Some(color(object));
                found_anything = true;
            }
        };
        read("colorLeft", &mut self.color_left);
        read("colorRight", &mut self.color_right);
        read("envColorRight", &mut self.env_color_right);
        read("envColorLeft", &mut self.env_color_left);
        read("envColorWhite", &mut self.env_color_white);
        read("envColorLeftBoost", &mut self.env_color_left_boost);
        read("envColorRightBoost", &mut self.env_color_right_boost);
        read("envColorWhiteBoost", &mut self.env_color_white_boost);
        read("obstacleColor", &mut self.obstacle_color);
        found_anything
    }
}

impl DifficultyDetails {
    fn deserialize(&mut self, value: &Value, custom_data_key: &str, prefix: &str) -> bool {
        let Some(custom_data) = value
            .as_object()
            .and_then(|object| object.get(custom_data_key))
            .and_then(Value::as_object)
        else {
            return false;
        };
        let key = |name: &str| format!("{prefix}{name}");

        if let Some(label) = string(custom_data, &key("difficultyLabel")) {
            self.custom_diff_label = Some(label);
        }
        if let Some(environment) = string(custom_data, &key("environmentType")) {
            self.environment_type = Some(environment);
        }
        if let Some(show) = custom_data.get(&key("showRotationNoteSpawnLines")).and_then(Value::as_bool) {
            self.show_rotation_note_spawn_lines = Some(show);
        }
        if let Some(one_saber) = custom_data.get(&key("oneSaber")).and_then(Value::as_bool) {
            self.one_saber = Some(one_saber);
        }
        strings_into(custom_data, &key("requirements"), &mut self.requirements);
        strings_into(custom_data, &key("suggestions"), &mut self.suggestions);
        strings_into(custom_data, &key("warnings"), &mut self.warnings);
        strings_into(custom_data, &key("information"), &mut self.information);

        let mut colors = CustomColors::default();
        if colors.deserialize(custom_data, prefix) {
            self.custom_colors = Some(colors);
        }
        true
    }
}

impl CharacteristicDetails {
    fn deserialize_v3(&mut self, value: &Value) -> bool {
        let Some(set) = value.as_object() else {
            return false;
        };
        if let Some(custom_data) = set.get("_customData").and_then(Value::as_object) {
            if let Some(label) = string(custom_data, "_characteristicLabel") {
                self.characteristic_label = Some(label);
            }
            if let Some(icon) = string(custom_data, "_characteristicIconImageFilename") {
                self.characteristic_icon_image_file_name = Some(icon);
            }
        }

        let Some(beatmaps) = set.get("_difficultyBeatmaps").and_then(Value::as_array) else {
            return false;
        };
        for beatmap in beatmaps {
            let difficulty = parse_difficulty(&member_string(beatmap, "_difficulty"));
            let details = self.difficulties.entry(difficulty).or_default();
            details.characteristic_name = self.characteristic_name.clone();
            details.difficulty = difficulty;
            details.deserialize(beatmap, "_customData", "_");
        }
        true
    }

    fn deserialize_v4(&mut self, data: &Object) {
        if let Some(label) = string(data, "label") {
            self.characteristic_label = Some(label);
        }
        if let Some(icon) = string(data, "iconPath") {
            self.characteristic_icon_image_file_name = Some(icon);
        }
    }
}

fn contributors_into(custom_data: &Object, key: &str, prefix: &str, out: &mut Vec<Contributor>) {
    let Some(array) = custom_data.get(key).and_then(Value::as_array) else {
        return;
    };
    for value in array {
        let field = |name: &str| member_string(value, &format!("{prefix}{name}"));
        out.push(Contributor {
            name: field("name"),
            role: field("role"),
            icon_path: field("iconPath").into(),
        });
    }
}

impl LevelDetails {
    fn deserialize_v3(&mut self, doc: &Object) -> bool {
        let mut found_everything = true;
        match doc.get("_difficultyBeatmapSets").and_then(Value::as_array) {
            Some(sets) => {
                for set in sets {
                    let name = member_string(set, "_beatmapCharacteristicName");
                    let details = self.characteristics.entry(name.clone()).or_default();
                    details.characteristic_name = name;
                    details.deserialize_v3(set);
                }
            }
            None => found_everything = false,
        }
        if let Some(custom_data) = doc.get("_customData").and_then(Value::as_object) {
            contributors_into(custom_data, "_contributors", "_", &mut self.contributors);
        }
        found_everything
    }

    fn deserialize_v4(&mut self, doc: &Object) -> bool {
        let mut found_everything = true;
        match doc.get("difficultyBeatmaps").and_then(Value::as_array) {
            Some(beatmaps) => {
                for beatmap in beatmaps {
                    let name = member_string(beatmap, "characteristic");
                    let difficulty = parse_difficulty(&member_string(beatmap, "difficulty"));
                    let characteristic = self.characteristics.entry(name.clone()).or_default();
                    characteristic.characteristic_name = name.clone();
                    let details = characteristic.difficulties.entry(difficulty).or_default();
                    details.characteristic_name = name;
                    details.deserialize(beatmap, "customData", "");
                }
            }
            None => found_everything = false,
        }
        if let Some(custom_data) = doc.get("customData").and_then(Value::as_object) {
            contributors_into(custom_data, "contributors", "", &mut self.contributors);
            if let Some(characteristic_data) = custom_data.get("characteristicData").and_then(Value::as_array) {
                for data in characteristic_data.iter().filter_map(Value::as_object) {
                    let Some(name) = string(data, "characteristic") else {
                        continue;
                    };
                    self.characteristics.entry(name).or_default().deserialize_v4(data);
                }
            }
        }
        found_everything
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn v3() {
        let doc: Value = serde_json::from_str(
            r#"{
                "_customData": {"_contributors": [{"_name": "A", "_role": "Mapper", "_iconPath": "a.png"}]},
                "_difficultyBeatmapSets": [{
                    "_beatmapCharacteristicName": "Standard",
                    "_customData": {"_characteristicLabel": "Std"},
                    "_difficultyBeatmaps": [
                        {"_difficulty": "Expert", "_customData": {
                            "_difficultyLabel": "Hard-ish",
                            "_requirements": ["Noodle Extensions", 5],
                            "_colorLeft": {"r": 0.5},
                            "_oneSaber": true
                        }},
                        {"_difficulty": "Easy"}
                    ]
                }]
            }"#,
        )
        .unwrap();
        let details = parse(&doc, SaveDataVersion::V3).unwrap();
        assert_eq!(details.contributors[0].icon_path, PathBuf::from("a.png"));
        let standard = details.characteristic("Standard").unwrap();
        assert_eq!(standard.characteristic_label.as_deref(), Some("Std"));
        let expert = details.difficulty("Standard", EXPERT).unwrap();
        assert_eq!(expert.difficulty, EXPERT);
        assert_eq!(expert.requirements, ["Noodle Extensions"]);
        assert_eq!(expert.one_saber, Some(true));
        let left = expert.custom_colors.as_ref().unwrap().color_left.unwrap();
        assert_eq!(left, Color { r: 0.5, g: 1.0, b: 1.0, a: 1.0 });
        // Present without custom data, as the entry is made before parsing it.
        assert!(details.difficulty("Standard", EASY).is_some());
    }

    #[test]
    fn v4() {
        let doc: Value = serde_json::from_str(
            r#"{
                "difficultyBeatmaps": [{"characteristic": "Lawless", "difficulty": "ExpertPlus",
                    "customData": {"showRotationNoteSpawnLines": false, "warnings": ["Flashing"]}}],
                "customData": {"characteristicData": [{"characteristic": "Lawless", "label": "LL"}]}
            }"#,
        )
        .unwrap();
        let details = parse(&doc, SaveDataVersion::V4).unwrap();
        let lawless = details.characteristic("Lawless").unwrap();
        assert_eq!(lawless.characteristic_label.as_deref(), Some("LL"));
        let diff = details.difficulty("Lawless", EXPERT_PLUS).unwrap();
        assert_eq!(diff.difficulty, EASY);
        assert_eq!(diff.show_rotation_note_spawn_lines, Some(false));
        assert_eq!(diff.warnings, ["Flashing"]);
    }

    #[test]
    fn missing_sets_fail() {
        let doc: Value = serde_json::from_str(r#"{"_customData": {}}"#).unwrap();
        assert_eq!(parse(&doc, SaveDataVersion::V3), None);
    }
}
