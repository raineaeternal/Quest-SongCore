//! The Info.dat of V4 maps.

use serde::Deserialize;
use serde_with::apply;

use crate::{CustomColor, Difficulty};

#[apply(
    Vec<_> => #[serde(deserialize_with = "crate::lenient_list")],
    String => #[serde(deserialize_with = "crate::lenient")],
    Song => #[serde(deserialize_with = "crate::lenient")],
    Audio => #[serde(deserialize_with = "crate::lenient")],
    InfoCustomData => #[serde(deserialize_with = "crate::lenient")],
)]
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default, rename_all = "camelCase")]
pub struct Info {
    pub version: String,
    pub song: Song,
    pub audio: Audio,
    pub song_preview_filename: String,
    pub cover_image_filename: String,
    pub environment_names: Vec<String>,
    pub color_schemes: Vec<ColorScheme>,
    pub difficulty_beatmaps: Vec<DifficultyBeatmap>,
    pub custom_data: InfoCustomData,
}

impl Info {
    pub fn from_json(json: &str) -> serde_json::Result<Self> {
        crate::from_json(json)
    }
}

#[apply(String => #[serde(deserialize_with = "crate::lenient")])]
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default, rename_all = "camelCase")]
pub struct Song {
    pub title: String,
    pub sub_title: String,
    pub author: String,
}

#[apply(
    String => #[serde(deserialize_with = "crate::lenient")],
    f32 => #[serde(deserialize_with = "crate::lenient")],
)]
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default, rename_all = "camelCase")]
pub struct Audio {
    pub song_filename: String,
    pub audio_data_filename: String,
    pub bpm: f32,
    pub lufs: f32,
    pub preview_start_time: f32,
    pub preview_duration: f32,
}

/// The colors are hex, like `#RRGGBBAA`.
#[apply(
    String => #[serde(deserialize_with = "crate::lenient")],
    bool => #[serde(deserialize_with = "crate::lenient")],
)]
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default, rename_all = "camelCase")]
pub struct ColorScheme {
    pub color_scheme_name: String,
    pub override_notes: bool,
    #[serde(rename = "saberAColor")]
    pub saber_a_color: String,
    #[serde(rename = "saberBColor")]
    pub saber_b_color: String,
    pub obstacles_color: String,
    pub override_lights: bool,
    pub environment_color0: String,
    pub environment_color1: String,
    #[serde(rename = "environmentColor0Boost")]
    pub environment_color0_boost: String,
    #[serde(rename = "environmentColor1Boost")]
    pub environment_color1_boost: String,
}

#[apply(
    String => #[serde(deserialize_with = "crate::lenient")],
    f32 => #[serde(deserialize_with = "crate::lenient")],
    i32 => #[serde(deserialize_with = "crate::lenient")],
    Option<_> => #[serde(deserialize_with = "crate::lenient")],
    BeatmapAuthors => #[serde(deserialize_with = "crate::lenient")],
    DifficultyCustomData => #[serde(deserialize_with = "crate::lenient")],
)]
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default, rename_all = "camelCase")]
pub struct DifficultyBeatmap {
    pub characteristic: String,
    pub difficulty: Option<Difficulty>,
    pub beatmap_authors: BeatmapAuthors,
    pub environment_name_idx: i32,
    pub beatmap_color_scheme_idx: i32,
    pub note_jump_movement_speed: f32,
    pub note_jump_start_beat_offset: f32,
    pub beatmap_data_filename: String,
    /// Empty without a lightshow.
    pub lightshow_data_filename: String,
    pub custom_data: DifficultyCustomData,
}

#[apply(Vec<_> => #[serde(deserialize_with = "crate::lenient_list")])]
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
pub struct BeatmapAuthors {
    pub mappers: Vec<String>,
    pub lighters: Vec<String>,
}

#[apply(Vec<_> => #[serde(deserialize_with = "crate::lenient_list")])]
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default, rename_all = "camelCase")]
pub struct InfoCustomData {
    pub contributors: Vec<Contributor>,
    pub characteristic_data: Vec<CharacteristicData>,
}

#[apply(
    String => #[serde(deserialize_with = "crate::lenient")],
    Option<_> => #[serde(deserialize_with = "crate::lenient")],
)]
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default, rename_all = "camelCase")]
pub struct CharacteristicData {
    pub characteristic: String,
    pub label: Option<String>,
    pub icon_path: Option<String>,
}

#[apply(String => #[serde(deserialize_with = "crate::lenient")])]
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default, rename_all = "camelCase")]
pub struct Contributor {
    pub name: String,
    pub role: String,
    /// Relative to the level's folder. Empty for none.
    pub icon_path: String,
}

#[apply(
    Vec<_> => #[serde(deserialize_with = "crate::lenient_list")],
    Option<_> => #[serde(deserialize_with = "crate::lenient")],
)]
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default, rename_all = "camelCase")]
pub struct DifficultyCustomData {
    pub difficulty_label: Option<String>,
    pub requirements: Vec<String>,
    pub suggestions: Vec<String>,
    pub warnings: Vec<String>,
    pub information: Vec<String>,
    pub one_saber: Option<bool>,
    pub show_rotation_note_spawn_lines: Option<bool>,
    #[serde(flatten)]
    pub colors: CustomColors,
}

#[apply(Option<_> => #[serde(deserialize_with = "crate::lenient")])]
#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq)]
#[serde(default, rename_all = "camelCase")]
pub struct CustomColors {
    pub color_left: Option<CustomColor>,
    pub color_right: Option<CustomColor>,
    pub env_color_left: Option<CustomColor>,
    pub env_color_right: Option<CustomColor>,
    pub env_color_white: Option<CustomColor>,
    pub env_color_left_boost: Option<CustomColor>,
    pub env_color_right_boost: Option<CustomColor>,
    pub env_color_white_boost: Option<CustomColor>,
    pub obstacle_color: Option<CustomColor>,
}

impl CustomColors {
    /// Whether the mapper chose no color.
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }
}
