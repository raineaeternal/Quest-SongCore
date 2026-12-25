//! What a level's Info.dat says, the same for every version of the format.
//! [`crate::details`] has what it says to mods.

use std::path::Path;

use beatmap_models::{Difficulty, v2, v4};

use crate::beatmap::BeatmapSource;
use crate::color::Color;
use crate::hash::DifficultyFiles;
use crate::level::{LevelFiles, has_legacy_color_overrides};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InfoVersion {
    /// Of V2 and V3 maps.
    V2,
    V4,
}

/// Serialized names of environments, which the game may not have.
#[derive(Clone, Debug, PartialEq)]
pub enum Environments {
    /// Each difficulty has an index into these.
    Listed(Vec<String>),
    /// For characteristics that do not rotate, and for those that do.
    ByRotation { still: String, rotating: String },
}

#[derive(Clone, Debug, PartialEq)]
pub struct ColorScheme {
    pub name: String,
    pub override_notes: bool,
    pub override_lights: bool,
    pub saber_a: Color,
    pub saber_b: Color,
    pub environment_0: Color,
    pub environment_1: Color,
    pub environment_0_boost: Color,
    pub environment_1_boost: Color,
    pub obstacles: Color,
}

/// One playable map. An absent file name is empty.
#[derive(Clone, Debug, PartialEq)]
pub struct DifficultyInfo {
    /// The characteristic's serialized name.
    pub characteristic: String,
    /// `None` if the game does not know its name.
    pub difficulty: Option<Difficulty>,
    pub beatmap: String,
    pub lightshow: String,
    pub jump_speed: f32,
    pub jump_offset: f32,
    /// Into [`Environments::Listed`].
    pub environment: i32,
    /// Into [`Info::color_schemes`]. Out of range for none.
    pub color_scheme: i32,
    pub mappers: Vec<String>,
    pub lighters: Vec<String>,
}

/// An absent text is empty.
#[derive(Clone, Debug, PartialEq)]
pub struct Info {
    pub version: InfoVersion,
    pub song_name: String,
    pub song_sub_name: String,
    pub song_author: String,
    pub mappers: Vec<String>,
    pub lighters: Vec<String>,
    pub bpm: f32,
    /// In LUFS.
    pub loudness: f32,
    pub time_offset: f32,
    pub preview_start: f32,
    pub preview_duration: f32,
    pub song_file: String,
    pub preview_file: String,
    pub cover_file: String,
    /// V4 only.
    pub audio_data_file: Option<String>,
    pub environments: Environments,
    pub color_schemes: Vec<ColorScheme>,
    pub difficulties: Vec<DifficultyInfo>,
}

/// What the game takes a level that does not say as.
const DEFAULT_LOUDNESS: f32 = -6.0;

impl From<v2::Info> for Info {
    fn from(info: v2::Info) -> Self {
        let environments = if info.environment_names.is_empty() {
            Environments::ByRotation {
                still: info.environment_name,
                rotating: info.all_directions_environment_name,
            }
        } else {
            Environments::Listed(info.environment_names)
        };
        let schemes = info.color_schemes.into_iter();
        let sets = info.difficulty_beatmap_sets.into_iter();
        let difficulties = sets.flat_map(|set| {
            let maps = set.difficulty_beatmaps.into_iter();
            maps.map(move |map| DifficultyInfo {
                characteristic: set.characteristic.clone(),
                difficulty: map.difficulty,
                beatmap: map.beatmap_filename,
                lightshow: String::new(),
                jump_speed: map.note_jump_movement_speed,
                jump_offset: map.note_jump_start_beat_offset,
                environment: map.environment_name_idx,
                color_scheme: map.beatmap_color_scheme_idx,
                mappers: Vec::new(),
                lighters: Vec::new(),
            })
        });
        Info {
            version: InfoVersion::V2,
            song_name: info.song_name,
            song_sub_name: info.song_sub_name,
            song_author: info.song_author_name,
            mappers: vec![info.level_author_name],
            lighters: Vec::new(),
            bpm: info.beats_per_minute,
            loudness: DEFAULT_LOUDNESS,
            time_offset: info.song_time_offset,
            preview_start: info.preview_start_time,
            preview_duration: info.preview_duration,
            preview_file: info.song_filename.clone(),
            song_file: info.song_filename,
            cover_file: info.cover_image_filename,
            audio_data_file: None,
            environments,
            color_schemes: schemes.map(|entry| entry.color_scheme.into()).collect(),
            difficulties: difficulties.collect(),
        }
    }
}

impl From<v4::Info> for Info {
    fn from(info: v4::Info) -> Self {
        let v4::Info { song, audio, .. } = info;
        let legacy_overrides = has_legacy_color_overrides(&info.version);
        let schemes = info.color_schemes.into_iter();
        let maps = info.difficulty_beatmaps.into_iter();
        let difficulties: Vec<_> = maps
            .map(|map| DifficultyInfo {
                characteristic: map.characteristic,
                difficulty: map.difficulty,
                beatmap: map.beatmap_data_filename,
                lightshow: map.lightshow_data_filename,
                jump_speed: map.note_jump_movement_speed,
                jump_offset: map.note_jump_start_beat_offset,
                environment: map.environment_name_idx,
                color_scheme: map.beatmap_color_scheme_idx,
                mappers: map.beatmap_authors.mappers,
                lighters: map.beatmap_authors.lighters,
            })
            .collect();
        Info {
            version: InfoVersion::V4,
            song_name: song.title,
            song_sub_name: song.sub_title,
            song_author: song.author,
            mappers: difficulties.iter().flat_map(|map| map.mappers.clone()).collect(),
            lighters: difficulties.iter().flat_map(|map| map.lighters.clone()).collect(),
            bpm: audio.bpm,
            loudness: if audio.lufs == 0.0 {
                DEFAULT_LOUDNESS
            } else {
                audio.lufs
            },
            time_offset: 0.0,
            preview_start: audio.preview_start_time,
            preview_duration: audio.preview_duration,
            preview_file: if info.song_preview_filename.is_empty() {
                audio.song_filename.clone()
            } else {
                info.song_preview_filename
            },
            song_file: audio.song_filename,
            cover_file: info.cover_image_filename,
            audio_data_file: Some(audio.audio_data_filename),
            environments: Environments::Listed(info.environment_names),
            color_schemes: schemes.map(|scheme| color_scheme_v4(&scheme, legacy_overrides)).collect(),
            difficulties,
        }
    }
}

impl From<v2::ColorScheme> for ColorScheme {
    fn from(scheme: v2::ColorScheme) -> Self {
        // The game takes an absent color as clear.
        let color = |color: Option<v2::Color>| {
            let v2::Color { r, g, b, a } = color?;
            Some(Color { r, g, b, a })
        };
        let color = |value| color(value).unwrap_or_default();
        ColorScheme {
            name: scheme.color_scheme_id,
            override_notes: true,
            override_lights: true,
            saber_a: color(scheme.saber_a_color),
            saber_b: color(scheme.saber_b_color),
            environment_0: color(scheme.environment_color0),
            environment_1: color(scheme.environment_color1),
            environment_0_boost: color(scheme.environment_color0_boost),
            environment_1_boost: color(scheme.environment_color1_boost),
            obstacles: color(scheme.obstacles_color),
        }
    }
}

/// `overrides` is whether the file predates the separate override flags.
fn color_scheme_v4(scheme: &v4::ColorScheme, overrides: bool) -> ColorScheme {
    ColorScheme {
        name: scheme.color_scheme_name.clone(),
        override_notes: overrides || scheme.override_notes,
        override_lights: overrides || scheme.override_lights,
        saber_a: Color::from_hex(&scheme.saber_a_color),
        saber_b: Color::from_hex(&scheme.saber_b_color),
        environment_0: Color::from_hex(&scheme.environment_color0),
        environment_1: Color::from_hex(&scheme.environment_color1),
        environment_0_boost: Color::from_hex(&scheme.environment_color0_boost),
        environment_1_boost: Color::from_hex(&scheme.environment_color1_boost),
        obstacles: Color::from_hex(&scheme.obstacles_color),
    }
}

impl Info {
    /// The files it names, in the level at `source`.
    pub fn files<'a>(&'a self, source: &'a BeatmapSource) -> LevelFiles<'a> {
        let difficulties = self.difficulties.iter().map(|map| DifficultyFiles {
            beatmap: Path::new(&map.beatmap),
            lightshow: Path::new(&map.lightshow),
        });
        LevelFiles {
            source,
            song: Path::new(&self.song_file),
            cover: Path::new(&self.cover_file),
            audio_data: self.audio_data_file.as_deref().map(Path::new),
            difficulties: difficulties.collect(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn v2_environments_and_colors() {
        let mut info = v2::Info {
            environment_name: "A".into(),
            all_directions_environment_name: "B".into(),
            song_filename: "song".into(),
            ..v2::Info::default()
        };
        let color = v2::Color { r: 0.5, ..v2::Color::default() };
        info.color_schemes.push(v2::ColorSchemeEntry {
            color_scheme: v2::ColorScheme {
                saber_a_color: Some(color),
                ..v2::ColorScheme::default()
            },
        });
        let old = Info::from(info.clone());
        let by_rotation = Environments::ByRotation { still: "A".into(), rotating: "B".into() };
        assert_eq!(old.environments, by_rotation);
        assert_eq!((&*old.preview_file, old.loudness), ("song", -6.0));
        assert_eq!(old.color_schemes[0].saber_a, Color::opaque(0.5, 0.0, 0.0));
        assert_eq!(old.color_schemes[0].obstacles, Color::default());

        info.environment_names = vec!["C".into()];
        let listed = Environments::Listed(vec!["C".into()]);
        assert_eq!(Info::from(info).environments, listed);
    }

    #[test]
    fn v4_authors_colors_and_defaults() {
        let map = |mapper: &str| v4::DifficultyBeatmap {
            beatmap_authors: v4::BeatmapAuthors {
                mappers: vec![mapper.into()],
                lighters: Vec::new(),
            },
            ..v4::DifficultyBeatmap::default()
        };
        let info = |version: &str| v4::Info {
            version: version.into(),
            audio: v4::Audio {
                song_filename: "song".into(),
                ..v4::Audio::default()
            },
            color_schemes: vec![v4::ColorScheme {
                override_notes: true,
                saber_a_color: "#F00".into(),
                ..v4::ColorScheme::default()
            }],
            difficulty_beatmaps: vec![map("A"), map("B")],
            ..v4::Info::default()
        };
        let new = Info::from(info("4.0.1"));
        assert_eq!(new.mappers, ["A", "B"]);
        assert_eq!((&*new.preview_file, new.loudness), ("song", -6.0));
        let scheme = &new.color_schemes[0];
        assert_eq!((scheme.override_notes, scheme.override_lights), (true, false));
        assert_eq!(scheme.saber_a, Color::opaque(1.0, 0.0, 0.0));
        assert_eq!(scheme.saber_b, Color::BLACK);
        assert!(Info::from(info("4.0.0")).color_schemes[0].override_lights);
    }
}
