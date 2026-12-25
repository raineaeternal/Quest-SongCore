//! What the level being played forces on the gameplay scene.
//!
//! Zenject makes these C++ custom types in each GameCore container, as declared
//! in `cpp/include/Overrides`. Their constructors call `init`, and the hooks that
//! inject them live as long as they do.

use anyhow::Result;
use bs_cordl::GlobalNamespace::GameplayCoreSceneSetupData;
use log::error;
use quest_hook::libil2cpp::{Il2CppObject, Il2CppString, unsafe_impl_reference_type};
use song_load_rs::details::DifficultyDetails;

use crate::config::CONFIG;
use crate::songs::{self, RuntimeSongLoader};
use crate::types::BeatmapKey;
use crate::zenject::{self, Container};

#[repr(C)]
pub struct OneSaberOverride {
    object: Il2CppObject,
    /// Whether the level says how many sabers it has.
    active: bool,
    one_saber: bool,
}
unsafe_impl_reference_type!(in quest_hook::libil2cpp for OneSaberOverride.object => "SongCore::Overrides"."OneSaberOverride");

#[repr(C)]
pub struct RotationSpawnLinesOverride {
    object: Il2CppObject,
    hide: bool,
}
unsafe_impl_reference_type!(in quest_hook::libil2cpp for RotationSpawnLinesOverride.object => "SongCore::Overrides"."RotationSpawnLinesOverride");

// The C++ asserts the same.
const _: () = assert!(size_of::<OneSaberOverride>() == 24);
const _: () = assert!(size_of::<RotationSpawnLinesOverride>() == 24);

impl OneSaberOverride {
    /// Reads the level that `container`, a GameCore one, is for.
    pub fn init(&mut self, container: Container) {
        let config = CONFIG.read().expect("the config lock is never poisoned");
        let disabled = config.disable_one_saber_override;
        drop(config);
        let one_saber = if disabled {
            None
        } else {
            of_level(container, |details| details.one_saber)
        };
        self.active = one_saber.is_some();
        self.one_saber = one_saber.unwrap_or(false);
    }

    /// The saber count the level forces, or `None` if it does not say.
    pub fn one_saber(&self) -> Option<bool> {
        self.active.then_some(self.one_saber)
    }
}

impl RotationSpawnLinesOverride {
    /// As [`OneSaberOverride::init`].
    pub fn init(&mut self, container: Container) {
        let show = of_level(container, |details| details.show_rotation_note_spawn_lines);
        self.hide = show == Some(false);
    }

    /// Whether the level hides its rotation spawn lines.
    pub fn hides(&self) -> bool {
        self.hide
    }
}

/// What `read` finds in the details of the custom level being played.
fn of_level<T>(
    container: Container,
    read: impl FnOnce(&DifficultyDetails) -> Option<T>,
) -> Option<T> {
    try_of_level(container, read).unwrap_or_else(|error| {
        error!("Cannot read what the level overrides: {error:#}");
        None
    })
}

fn try_of_level<T>(
    container: Container,
    read: impl FnOnce(&DifficultyDetails) -> Option<T>,
) -> Result<Option<T>> {
    let setup = zenject::try_resolve::<GameplayCoreSceneSetupData>(container)?;
    let songs = songs::of(zenject::try_resolve::<RuntimeSongLoader>(container)?);
    let (Some(setup), Some(songs)) = (setup.as_ref(), songs) else {
        return Ok(None);
    };
    let Some(id) = setup.beatmapLevel.as_ref().and_then(|level| level.levelID.as_ref()) else {
        return Ok(None);
    };
    let Some((_, level)) = songs.by_id(&Il2CppString::to_string_lossy(id)) else {
        return Ok(None);
    };
    let key = BeatmapKey::of(&setup.beatmapKey);
    let Some(info) = songs.characteristics.by_characteristic(key.characteristic) else {
        return Ok(None);
    };
    let details = songs::difficulty_details(&level, &info.serialized_name, key.difficulty.0);
    Ok(details.and_then(read))
}
