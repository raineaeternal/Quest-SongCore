//! The Info.dat of V2 and V3 maps.
//!
//! The custom data says the same as in [`v4`], under other names. So the structs
//! here for it only have the names, and serde fills in the ones of `v4`.

use serde::{Deserialize, Deserializer};
use serde_json::Value;
use serde_with::apply;

use crate::{CustomColor, Difficulty, v4};

#[apply(
    Vec<_> => #[serde(deserialize_with = "crate::lenient_list")],
    String => #[serde(deserialize_with = "crate::lenient")],
    f32 => #[serde(deserialize_with = "crate::lenient")],
    InfoCustomData => #[serde(deserialize_with = "crate::lenient")],
)]
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
pub struct Info {
    #[serde(rename = "_songName")]
    pub song_name: String,
    #[serde(rename = "_songSubName")]
    pub song_sub_name: String,
    #[serde(rename = "_songAuthorName")]
    pub song_author_name: String,
    #[serde(rename = "_levelAuthorName")]
    pub level_author_name: String,
    #[serde(rename = "_beatsPerMinute")]
    pub beats_per_minute: f32,
    #[serde(rename = "_songTimeOffset")]
    pub song_time_offset: f32,
    #[serde(rename = "_previewStartTime")]
    pub preview_start_time: f32,
    #[serde(rename = "_previewDuration")]
    pub preview_duration: f32,
    #[serde(rename = "_songFilename")]
    pub song_filename: String,
    #[serde(rename = "_coverImageFilename")]
    pub cover_image_filename: String,
    #[serde(rename = "_environmentName")]
    pub environment_name: String,
    #[serde(rename = "_allDirectionsEnvironmentName")]
    pub all_directions_environment_name: String,
    #[serde(rename = "_environmentNames")]
    pub environment_names: Vec<String>,
    #[serde(rename = "_colorSchemes")]
    pub color_schemes: Vec<ColorSchemeEntry>,
    #[serde(rename = "_difficultyBeatmapSets")]
    pub difficulty_beatmap_sets: Vec<DifficultyBeatmapSet>,
    #[serde(rename = "_customData")]
    pub custom_data: InfoCustomData,
}

impl Info {
    pub fn from_json(json: &str) -> serde_json::Result<Self> {
        crate::from_json(json)
    }
}

#[apply(ColorScheme => #[serde(deserialize_with = "crate::lenient")])]
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default, rename_all = "camelCase")]
pub struct ColorSchemeEntry {
    pub color_scheme: ColorScheme,
}

#[apply(
    String => #[serde(deserialize_with = "crate::lenient")],
    Option<_> => #[serde(deserialize_with = "crate::lenient")],
)]
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default, rename_all = "camelCase")]
pub struct ColorScheme {
    pub color_scheme_id: String,
    #[serde(rename = "saberAColor")]
    pub saber_a_color: Option<Color>,
    #[serde(rename = "saberBColor")]
    pub saber_b_color: Option<Color>,
    pub environment_color0: Option<Color>,
    pub environment_color1: Option<Color>,
    #[serde(rename = "environmentColor0Boost")]
    pub environment_color0_boost: Option<Color>,
    #[serde(rename = "environmentColor1Boost")]
    pub environment_color1_boost: Option<Color>,
    pub obstacles_color: Option<Color>,
}

/// Opaque without `a`, as in PC SongCore. The game takes 0, which leaves
/// grouped lights dark.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq)]
#[serde(default)]
pub struct Color {
    pub r: f32,
    pub g: f32,
    pub b: f32,
    pub a: f32,
}

impl Default for Color {
    fn default() -> Self {
        Color {
            r: 0.0,
            g: 0.0,
            b: 0.0,
            a: 1.0,
        }
    }
}

#[apply(
    Vec<_> => #[serde(deserialize_with = "crate::lenient_list")],
    String => #[serde(deserialize_with = "crate::lenient")],
    SetCustomData => #[serde(deserialize_with = "crate::lenient")],
)]
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
pub struct DifficultyBeatmapSet {
    #[serde(rename = "_beatmapCharacteristicName")]
    pub characteristic: String,
    #[serde(rename = "_difficultyBeatmaps")]
    pub difficulty_beatmaps: Vec<DifficultyBeatmap>,
    #[serde(rename = "_customData")]
    pub custom_data: SetCustomData,
}

#[apply(
    String => #[serde(deserialize_with = "crate::lenient")],
    f32 => #[serde(deserialize_with = "crate::lenient")],
    i32 => #[serde(deserialize_with = "crate::lenient")],
    Option<_> => #[serde(deserialize_with = "crate::lenient")],
)]
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
pub struct DifficultyBeatmap {
    #[serde(rename = "_difficulty")]
    pub difficulty: Option<Difficulty>,
    #[serde(rename = "_beatmapFilename")]
    pub beatmap_filename: String,
    #[serde(rename = "_noteJumpMovementSpeed")]
    pub note_jump_movement_speed: f32,
    #[serde(rename = "_noteJumpStartBeatOffset")]
    pub note_jump_start_beat_offset: f32,
    #[serde(rename = "_beatmapColorSchemeIdx")]
    pub beatmap_color_scheme_idx: i32,
    #[serde(rename = "_environmentNameIdx")]
    pub environment_name_idx: i32,
    #[serde(rename = "_customData", deserialize_with = "difficulty_custom_data")]
    pub custom_data: v4::DifficultyCustomData,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
pub struct InfoCustomData {
    #[serde(rename = "_contributors", deserialize_with = "contributors")]
    pub contributors: Vec<v4::Contributor>,
}

#[apply(Option<_> => #[serde(deserialize_with = "crate::lenient")])]
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
pub struct SetCustomData {
    #[serde(rename = "_characteristicLabel")]
    pub characteristic_label: Option<String>,
    #[serde(rename = "_characteristicIconImageFilename")]
    pub characteristic_icon_image_filename: Option<String>,
}

#[apply(String => #[serde(deserialize_with = "crate::lenient")])]
#[derive(Default, Deserialize)]
#[serde(default, remote = "v4::Contributor")]
struct Contributor {
    #[serde(rename = "_name")]
    name: String,
    #[serde(rename = "_role")]
    role: String,
    #[serde(rename = "_iconPath")]
    icon_path: String,
}

#[apply(
    Vec<_> => #[serde(deserialize_with = "crate::lenient_list")],
    Option<_> => #[serde(deserialize_with = "crate::lenient")],
)]
#[derive(Default, Deserialize)]
#[serde(default, remote = "v4::DifficultyCustomData")]
struct DifficultyCustomData {
    #[serde(rename = "_difficultyLabel")]
    difficulty_label: Option<String>,
    #[serde(rename = "_requirements")]
    requirements: Vec<String>,
    #[serde(rename = "_suggestions")]
    suggestions: Vec<String>,
    #[serde(rename = "_warnings")]
    warnings: Vec<String>,
    #[serde(rename = "_information")]
    information: Vec<String>,
    #[serde(rename = "_oneSaber")]
    one_saber: Option<bool>,
    #[serde(rename = "_showRotationNoteSpawnLines")]
    show_rotation_note_spawn_lines: Option<bool>,
    #[serde(flatten, with = "CustomColors")]
    colors: v4::CustomColors,
}

#[apply(Option<_> => #[serde(deserialize_with = "crate::lenient")])]
#[derive(Default, Deserialize)]
#[serde(default, remote = "v4::CustomColors")]
struct CustomColors {
    #[serde(rename = "_colorLeft")]
    color_left: Option<CustomColor>,
    #[serde(rename = "_colorRight")]
    color_right: Option<CustomColor>,
    #[serde(rename = "_envColorLeft")]
    env_color_left: Option<CustomColor>,
    #[serde(rename = "_envColorRight")]
    env_color_right: Option<CustomColor>,
    #[serde(rename = "_envColorWhite")]
    env_color_white: Option<CustomColor>,
    #[serde(rename = "_envColorLeftBoost")]
    env_color_left_boost: Option<CustomColor>,
    #[serde(rename = "_envColorRightBoost")]
    env_color_right_boost: Option<CustomColor>,
    #[serde(rename = "_envColorWhiteBoost")]
    env_color_white_boost: Option<CustomColor>,
    #[serde(rename = "_obstacleColor")]
    obstacle_color: Option<CustomColor>,
}

/// [`crate::lenient`] for the struct here.
fn difficulty_custom_data<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<v4::DifficultyCustomData, D::Error> {
    let data = Value::deserialize(deserializer)?;
    Ok(DifficultyCustomData::deserialize(data).unwrap_or_default())
}

/// [`crate::lenient_list`] for the struct here.
fn contributors<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<Vec<v4::Contributor>, D::Error> {
    let items: Vec<Value> = crate::lenient_list(deserializer)?;
    Ok(items.into_iter().filter_map(|item| Contributor::deserialize(item).ok()).collect())
}
