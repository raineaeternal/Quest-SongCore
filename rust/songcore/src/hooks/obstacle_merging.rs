//! Stops the game merging the obstacles of custom levels.

use std::sync::atomic::AtomicBool;
use std::sync::atomic::Ordering::Relaxed;

use bs_cordl::GlobalNamespace::{
    BeatmapDataObstaclesMergingTransform, BeatmapDataTransformHelper, BeatmapLevel,
    EnvironmentInfoSO, GameplayModifiers, IReadonlyBeatmapData, PlayerSpecificSettings,
};
use bs_cordl::Zenject::DiContainer;
use lapiz_rs::affinity_hook;
use quest_hook::libil2cpp::{Gc, Il2CppObject, unsafe_impl_reference_type};

use crate::beatmap::GameLevel;
use crate::types::BeatmapKey;

/// The C++ custom type that Zenject makes in the Menu container, as declared in
/// `cpp/include/Overrides/ObstacleMergingOverride.hpp`. Not in GameCore, because the game
/// prepares the map before it makes that container. The menu's stays during a level.
#[repr(C)]
pub struct ObstacleMergingOverride {
    object: Il2CppObject,
    /// Whether the map that the game is preparing is of a custom level. Atomic, because the
    /// game may prepare it on another thread.
    keep: AtomicBool,
}
unsafe_impl_reference_type!(in quest_hook::libil2cpp for ObstacleMergingOverride.object => "SongCore::Overrides"."ObstacleMergingOverride");

// The C++ asserts the same.
const _: () = assert!(size_of::<ObstacleMergingOverride>() == 24);

pub fn install(container: &mut DiContainer) {
    install_in!(container, create_transformed_beatmap_data, create_merged_obstacles);
}

#[affinity_hook(BeatmapDataTransformHelper::CreateTransformedBeatmapData)]
#[inject(ObstacleMergingOverride)]
fn create_transformed_beatmap_data(
    data: Gc<IReadonlyBeatmapData>,
    #[untyped] key: BeatmapKey,
    level: Gc<BeatmapLevel>,
    modifiers: Gc<GameplayModifiers>,
    settings: Gc<PlayerSpecificSettings>,
    environment: Gc<EnvironmentInfoSO>,
    screen_displacement: bool,
) -> Gc<IReadonlyBeatmapData> {
    if let Some(merging) = create_transformed_beatmap_data.injected().as_ref() {
        let is_custom = GameLevel::of(level).as_ref().is_some_and(GameLevel::is_custom);
        merging.keep.store(is_custom, Relaxed);
    }
    create_transformed_beatmap_data.original(
        data,
        key,
        level,
        modifiers,
        settings,
        environment,
        screen_displacement,
    )
}

/// The hook above calls this, which does not get the level. Final, because it skips the
/// original, see `note_spawn_lines`.
#[affinity_hook(BeatmapDataObstaclesMergingTransform::CreateTransformedData, final)]
#[inject(ObstacleMergingOverride)]
fn create_merged_obstacles(data: Gc<IReadonlyBeatmapData>) -> Gc<IReadonlyBeatmapData> {
    let merging = create_merged_obstacles.injected();
    if merging.as_ref().is_some_and(|merging| merging.keep.load(Relaxed)) {
        return data;
    }
    create_merged_obstacles.original(data)
}
