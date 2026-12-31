//! What the levels need from the game, read once so that all threads can use it.

use std::collections::HashMap;

use anyhow::{Context, Result};
use bs_cordl::GlobalNamespace::{EnvironmentType, EnvironmentsListModel};
use quest_hook::libil2cpp::{Il2CppString, NonNullGc};
use song_load_rs::info::{DifficultyInfo, Environments};

use crate::characteristics::Characteristics;
use crate::types::Characteristic;
use crate::utils::ExceptionText;

/// What levels need to know from the game. Read once for each refresh, and then used by all
/// threads.
pub(super) struct Game {
    /// By serialized name.
    characteristics: HashMap<String, GameCharacteristic>,
    /// The serialized names by themselves, and by the environments' regular names, which
    /// some levels have instead.
    environments: HashMap<String, String>,
    default_environment: String,
    /// For levels that rotate.
    default_circle_environment: String,
}

/// What levels need to know about a characteristic.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct GameCharacteristic {
    pub value: Characteristic,
    pub rotation: Rotation,
}

/// Whether the notes of a characteristic come from all around the player.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Rotation {
    Still,
    /// As in 360 and 90 degree maps.
    Rotating,
}

impl Game {
    /// Any thread. The environments are Unity objects, but this only reads their fields.
    pub(super) fn read(
        mut model: NonNullGc<EnvironmentsListModel>,
        characteristics: &Characteristics,
    ) -> Result<Self> {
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
                    let rotation = if info.contains_rotation_events {
                        Rotation::Rotating
                    } else {
                        Rotation::Still
                    };
                    let value = Characteristic(info.sorting_order);
                    (info.serialized_name, GameCharacteristic { value, rotation })
                })
                .collect(),
            environments,
            default_environment,
            default_circle_environment,
        })
    }

    /// By serialized name. Fails if the game does not have it.
    pub(super) fn characteristic(&self, name: &str) -> Result<GameCharacteristic> {
        let found = self.characteristics.get(name).copied();
        found.with_context(|| format!("unknown characteristic '{name}'"))
    }

    /// Whether both have the same characteristic with this name, or neither has one.
    pub(super) fn has_same_characteristic(&self, other: &Game, name: &str) -> bool {
        self.characteristics.get(name) == other.characteristics.get(name)
    }

    /// The serialized name of the environment for `map`, one of a level's difficulties. Fails if it
    /// has an index that is not in the level's list.
    pub(super) fn environment(
        &self,
        environments: &Environments,
        map: &DifficultyInfo,
        rotation: Rotation,
    ) -> Result<&str> {
        let (name, default) = match environments {
            Environments::Listed(names) => {
                let index = usize::try_from(map.environment).ok();
                let name = index.and_then(|index| names.get(index)).with_context(|| {
                    let index = map.environment;
                    let count = names.len();
                    format!("environment index {index} is out of range for {count} environments")
                })?;
                (name, &self.default_environment)
            }
            // Old maps have one for each kind of characteristic, instead of a list.
            Environments::ByRotation { still, rotating } => match rotation {
                Rotation::Still => (still, &self.default_environment),
                Rotation::Rotating => (rotating, &self.default_circle_environment),
            },
        };
        // The default if the game does not have it.
        Ok(self.environments.get(name).unwrap_or(default))
    }
}
