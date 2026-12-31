//! The parts of an Info.dat's custom data that SongCore itself reads.

use std::collections::HashMap;

use beatmap_models::v4::{Contributor, DifficultyCustomData};
use beatmap_models::{Difficulty, v2, v4};

#[derive(Clone, Debug, Default, PartialEq)]
pub struct CharacteristicDetails {
    pub label: Option<String>,
    /// Relative to the level's folder.
    pub icon: Option<String>,
    pub difficulties: HashMap<Difficulty, DifficultyCustomData>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct LevelDetails {
    /// By serialized name. Has every characteristic and difficulty of the level,
    /// also those without custom data.
    pub characteristics: HashMap<String, CharacteristicDetails>,
    pub contributors: Vec<Contributor>,
}

impl From<&v2::Info> for LevelDetails {
    fn from(info: &v2::Info) -> Self {
        let mut characteristics = HashMap::<_, CharacteristicDetails>::new();
        for set in &info.difficulty_beatmap_sets {
            let details = characteristics.entry(set.characteristic.clone()).or_default();
            details.label = set.custom_data.characteristic_label.clone();
            details.icon = set.custom_data.characteristic_icon_image_filename.clone();
            for map in &set.difficulty_beatmaps {
                // Of duplicates, the game plays the first.
                if let Some(difficulty) = map.difficulty {
                    details.difficulties.entry(difficulty).or_insert_with(|| map.custom_data.clone());
                }
            }
        }
        LevelDetails {
            characteristics,
            contributors: info.custom_data.contributors.clone(),
        }
    }
}

impl From<&v4::Info> for LevelDetails {
    fn from(info: &v4::Info) -> Self {
        let mut characteristics = HashMap::<_, CharacteristicDetails>::new();
        for map in &info.difficulty_beatmaps {
            let details = characteristics.entry(map.characteristic.clone()).or_default();
            // Of duplicates, the game plays the first.
            if let Some(difficulty) = map.difficulty {
                details.difficulties.entry(difficulty).or_insert_with(|| map.custom_data.clone());
            }
        }
        for data in &info.custom_data.characteristic_data {
            let details = characteristics.entry(data.characteristic.clone()).or_default();
            details.label = data.label.clone();
            details.icon = data.icon_path.clone();
        }
        LevelDetails {
            characteristics,
            contributors: info.custom_data.contributors.clone(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn v2() {
        let map = |difficulty, custom_data| v2::DifficultyBeatmap {
            difficulty: Some(difficulty),
            custom_data,
            ..v2::DifficultyBeatmap::default()
        };
        let expert = DifficultyCustomData {
            one_saber: Some(true),
            ..DifficultyCustomData::default()
        };
        let details = LevelDetails::from(&v2::Info {
            difficulty_beatmap_sets: vec![v2::DifficultyBeatmapSet {
                characteristic: "Standard".into(),
                difficulty_beatmaps: vec![
                    map(Difficulty::Expert, expert.clone()),
                    map(Difficulty::Easy, DifficultyCustomData::default()),
                    // A duplicate, which does not count.
                    map(Difficulty::Expert, DifficultyCustomData::default()),
                ],
                ..v2::DifficultyBeatmapSet::default()
            }],
            ..v2::Info::default()
        });
        let standard = &details.characteristics["Standard"];
        assert_eq!(standard.difficulties[&Difficulty::Expert], expert);
        // There without custom data too.
        assert_eq!(standard.difficulties[&Difficulty::Easy], DifficultyCustomData::default());
    }

    #[test]
    fn v4_labels_are_in_the_level() {
        let details = LevelDetails::from(&v4::Info {
            difficulty_beatmaps: vec![v4::DifficultyBeatmap {
                characteristic: "Lawless".into(),
                difficulty: Some(Difficulty::Hard),
                ..v4::DifficultyBeatmap::default()
            }],
            custom_data: v4::InfoCustomData {
                characteristic_data: vec![v4::CharacteristicData {
                    characteristic: "Lawless".into(),
                    label: Some("LL".into()),
                    icon_path: None,
                }],
                ..v4::InfoCustomData::default()
            },
            ..v4::Info::default()
        });
        let lawless = &details.characteristics["Lawless"];
        assert_eq!(lawless.label.as_deref(), Some("LL"));
        assert!(lawless.difficulties.contains_key(&Difficulty::Hard));
    }
}
