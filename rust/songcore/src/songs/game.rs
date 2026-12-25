//! What the levels need from the game, read once so that all threads can use it.

use std::collections::HashMap;

use anyhow::{Context, Result};
use bs_cordl::GlobalNamespace::{EnvironmentType, EnvironmentsListModel};
use quest_hook::libil2cpp::{Il2CppString, NonNullGc};
use song_load_rs::info::{DifficultyInfo, Environments};

use crate::characteristics::Characteristics;
use crate::runtime::assert_main_thread;
use crate::types::{Characteristic, CharacteristicDifficulty, Difficulty};
use crate::utils::ExceptionText;

/// What levels need to know from the game. Read once for each refresh on the main
/// thread, because it is in Unity objects, and then used by all threads.
pub(super) struct Game {
    /// By serialized name: the game's value, and whether they rotate.
    characteristics: HashMap<String, (Characteristic, bool)>,
    /// The serialized names by themselves, and by the environments' regular names, which
    /// some levels have instead.
    environments: HashMap<String, String>,
    default_environment: String,
    /// For levels that rotate.
    default_circle_environment: String,
}

impl Game {
    /// Main thread.
    pub(super) fn read(
        mut model: NonNullGc<EnvironmentsListModel>,
        characteristics: &Characteristics,
    ) -> Result<Self> {
        // The environments are Unity objects.
        assert_main_thread();
        let mut default = |of: EnvironmentType| {
            let info = model.GetFirstEnvironmentInfoWithType(of).exception_text()?;
            let name = info.as_ref().context("there is no default environment")?._serializedName;
            Ok::<_, anyhow::Error>(name.as_ref().context("it has no name")?.to_string_lossy())
        };
        let default_environment = default(EnvironmentType::Normal)?;
        let default_circle_environment = default(EnvironmentType::Circle)?;

        let infos = model._envInfos.as_ref().context("there are no environments")?;
        let mut environments = HashMap::new();
        let mut regular = Vec::new();
        for info in infos.as_slice().iter().filter_map(|info| info.as_ref()) {
            let Some(serialized) = info._serializedName.as_ref().map(Il2CppString::to_string_lossy) else {
                continue;
            };
            if let Some(name) = info._environmentName.as_ref() {
                regular.push((name.to_string_lossy(), serialized.clone()));
            }
            environments.insert(serialized.clone(), serialized);
        }
        for (name, serialized) in regular {
            environments.entry(name).or_insert(serialized);
        }
        Ok(Game {
            characteristics: characteristics
                .all()
                .into_iter()
                .map(|info| {
                    let value = Characteristic(info.sorting_order);
                    (info.serialized_name, (value, info.contains_rotation_events))
                })
                .collect(),
            environments,
            default_environment,
            default_circle_environment,
        })
    }

    /// The game's key for a difficulty, and whether it rotates.
    pub(super) fn key(&self, map: &DifficultyInfo) -> Result<(CharacteristicDifficulty, bool)> {
        let name = &map.characteristic;
        let &(characteristic, rotates) = self
            .characteristics
            .get(name)
            .with_context(|| format!("unknown characteristic '{name}'"))?;
        let difficulty = map.difficulty.context("unknown difficulty")?;
        let difficulty = Difficulty(difficulty as i32);
        Ok((CharacteristicDifficulty { characteristic, difficulty }, rotates))
    }

    /// Whether both have the same characteristic with this name, or neither has one.
    pub(super) fn has_same_characteristic(&self, other: &Game, name: &str) -> bool {
        self.characteristics.get(name) == other.characteristics.get(name)
    }

    /// Serialized names of the environments that difficulties have an index into.
    pub(super) fn environments(&self, environments: &Environments) -> Vec<&str> {
        // The default if the game does not have it.
        let find = |name, default| self.environments.get(name).unwrap_or(default).as_str();
        match environments {
            Environments::Listed(names) => {
                names.iter().map(|name| find(name, &self.default_environment)).collect()
            }
            Environments::ByRotation { still, rotating } => vec![
                find(still, &self.default_environment),
                find(rotating, &self.default_circle_environment),
            ],
        }
    }
}
