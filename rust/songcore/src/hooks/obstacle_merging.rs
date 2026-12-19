//! Stops the game merging the obstacles of custom levels.

use std::sync::atomic::{AtomicBool, Ordering};

use bs_cordl::GlobalNamespace::{
    BeatmapKey, BeatmapLevel, EnvironmentInfoSO, GameplayModifiers, IReadonlyBeatmapData,
    PlayerSpecificSettings,
};
use quest_hook::hook;
use quest_hook::libil2cpp::Gc;

use super::custom_id;

pub fn install() {
    install!(create_transformed_beatmap_data, create_merged_obstacles,);
}

static BYPASS_OBSTACLE_MERGING: AtomicBool = AtomicBool::new(false);

#[hook("", "BeatmapDataTransformHelper", "CreateTransformedBeatmapData")]
fn create_transformed_beatmap_data(
    data: Gc<IReadonlyBeatmapData>,
    key: BeatmapKey,
    level: Gc<BeatmapLevel>,
    modifiers: Gc<GameplayModifiers>,
    settings: Gc<PlayerSpecificSettings>,
    environment: Gc<EnvironmentInfoSO>,
    screen_displacement: bool,
) -> Gc<IReadonlyBeatmapData> {
    let custom = level
        .as_ref()
        .is_some_and(|level| custom_id(level.levelID, songcore_core::CUSTOM_LEVEL_PREFIX));
    BYPASS_OBSTACLE_MERGING.store(custom, Ordering::Relaxed);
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

#[hook("", "BeatmapDataObstaclesMergingTransform", "CreateTransformedData")]
fn create_merged_obstacles(data: Gc<IReadonlyBeatmapData>) -> Gc<IReadonlyBeatmapData> {
    if BYPASS_OBSTACLE_MERGING.load(Ordering::Relaxed) {
        return data;
    }
    create_merged_obstacles.original(data)
}
