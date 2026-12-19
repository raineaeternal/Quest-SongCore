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

use bs_cordl::GlobalNamespace::{
    BeatmapLevel, BeatmapObjectSpawnController_InitData, GameplayCoreInstaller,
    VariableMovementDataProvider,
};
use log::error;
use quest_hook::hook;
use quest_hook::libil2cpp::Gc;

pub fn install() {
    install!(install_bindings,);
}

#[hook("", "GameplayCoreInstaller", "InstallBindings")]
fn install_bindings(this: &mut GameplayCoreInstaller) {
    install_bindings.original(this);

    // Copy what is needed out first: reading a field of the base Installer
    // borrows the whole installer, so nothing else can be read while the
    // container is borrowed mutably.
    let (mut level, gameplay_type, characteristic, difficulty) = {
        let Some(setup) = this._sceneSetupData.as_ref() else {
            return;
        };
        (
            setup.beatmapLevel,
            setup.beatmapKey.gameplayType.clone(),
            setup.beatmapKey.characteristic.clone(),
            setup.beatmapKey.difficulty.clone(),
        )
    };
    // The container is a property of the installer base, MonoInstallerBase.
    let Some(container) = this._Container_k__BackingField.as_mut() else {
        error!("GameplayCoreInstaller::InstallBindings ran without a container");
        return;
    };

    // The level's own speed, when it is negative past the game's minimum.
    if let Some(level_ref) = level.as_mut() {
        let speed = match level_ref
            .GetDifficultyBeatmapData_GameplayType_BeatmapCharacteristic_BeatmapDifficulty1(
                gameplay_type,
                characteristic,
                difficulty,
            ) {
            Ok(basic) if !basic.is_null() => Some(basic.noteJumpMovementSpeed),
            Ok(_) => None,
            Err(error) => {
                error!("GetDifficultyBeatmapData threw: {error:?}");
                None
            }
        };
        if let Some(speed) =
            speed.filter(|speed| *speed <= -VariableMovementDataProvider::kMinNoteJumpMovementSpeed)
            && let Ok(mut init) = container.Resolve_2::<Gc<BeatmapObjectSpawnController_InitData>>()
            && !init.is_null()
        {
            init.noteJumpMovementSpeed = speed;
        }
    }

    // Bind the level itself, as PC SongCore's BindBeatmapLevelHook did.
    if let Ok(mut binder) = container.Bind_0::<Gc<BeatmapLevel>>()
        && let Ok(mut scope) = binder.FromInstance(level)
    {
        if let Err(error) = scope.AsSingle() {
            error!("Binding the BeatmapLevel threw: {error:?}");
        }
    }
}
