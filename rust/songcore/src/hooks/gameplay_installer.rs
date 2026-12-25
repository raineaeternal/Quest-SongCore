//! Finishes the bindings `GameplayCoreInstaller::InstallBindings` left.
//!
//! The game clamps the note jump speed positive while building
//! `BeatmapObjectSpawnController.InitData`. hooks/movement.rs keeps
//! `VariableMovementDataProvider` from clamping it again every frame, but its
//! initial value is already clamped without the patch here, so a negative
//! speed from the level still would not survive.
//!
//! The one saber override used to live here too, mutating the characteristic's
//! `_numberOfColors`. That field no longer exists (NumberOfColors is now a
//! computed static `BeatmapCharacteristicExtensions` method), so the override
//! goes through overrides.rs and hooks/one_saber.rs instead.

use anyhow::Result;
use bs_cordl::GlobalNamespace::{
    BeatmapLevel, BeatmapObjectSpawnController_InitData, GameplayCoreInstaller,
    GameplayCoreSceneSetupData, VariableMovementDataProvider,
};
use bs_cordl::Zenject::DiContainer;
use log::error;
use quest_hook::hook;
use quest_hook::libil2cpp::{Gc, NonNullGc};

use crate::utils::ExceptionText;

pub fn install() {
    install!(install_bindings);
}

#[hook("", "GameplayCoreInstaller", "InstallBindings")]
fn install_bindings(this: &mut GameplayCoreInstaller) {
    install_bindings.original(this);

    let Some(setup) = this._sceneSetupData.as_nonnull() else {
        return;
    };
    // The container is a property of the installer base, MonoInstallerBase.
    let Some(container) = this._Container_k__BackingField.as_nonnull() else {
        return error!("GameplayCoreInstaller.InstallBindings ran without a container");
    };
    if let Err(error) = keep_negative_speed(setup, container) {
        error!("Cannot keep the level's note jump speed: {error:#}");
    }
    if let Err(error) = bind_level(setup.beatmapLevel, container) {
        error!("Cannot bind the BeatmapLevel: {error:#}");
    }
}

/// Restores the level's own speed, if it is negative past the game's minimum.
fn keep_negative_speed(
    setup: NonNullGc<GameplayCoreSceneSetupData>,
    mut container: NonNullGc<DiContainer>,
) -> Result<()> {
    let Some(mut level) = setup.beatmapLevel.as_nonnull() else {
        return Ok(());
    };
    let key = &setup.beatmapKey;
    let data = level
        .GetDifficultyBeatmapData_GameplayType_BeatmapCharacteristic_BeatmapDifficulty1(
            key.gameplayType,
            key.characteristic,
            key.difficulty,
        )
        .exception_text()?;
    let Some(data) = data.as_ref() else {
        return Ok(());
    };
    let speed = data.noteJumpMovementSpeed;
    if speed > -VariableMovementDataProvider::kMinNoteJumpMovementSpeed {
        return Ok(());
    }
    let mut init = container
        .Resolve_2::<Gc<BeatmapObjectSpawnController_InitData>>()
        .exception_text()?;
    if let Some(init) = init.as_mut() {
        init.noteJumpMovementSpeed = speed;
    }
    Ok(())
}

/// As PC SongCore's BindBeatmapLevelHook did.
fn bind_level(level: Gc<BeatmapLevel>, mut container: NonNullGc<DiContainer>) -> Result<()> {
    container
        .Bind_0::<Gc<BeatmapLevel>>()
        .exception_text()?
        .FromInstance(level)
        .exception_text()?
        .AsSingle()
        .exception_text()?;
    Ok(())
}
