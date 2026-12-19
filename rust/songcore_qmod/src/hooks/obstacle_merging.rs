//! Stops the game merging the obstacles of custom levels.

use std::sync::atomic::{AtomicBool, Ordering};

use bs_cordl::GlobalNamespace::{
    BeatmapKey, BeatmapLevel, EnvironmentInfoSO, GameplayModifiers, IReadonlyBeatmapData,
    PlayerSpecificSettings,
};
use quest_hook::hook;
use quest_hook::libil2cpp::{Gc, Il2CppString};

pub fn install() {
    install!(create_transformed_beatmap_data, create_merged_obstacles,);
}

static BYPASS_OBSTACLE_MERGING: AtomicBool = AtomicBool::new(false);

fn is_custom_level(level: Gc<BeatmapLevel>) -> bool {
    level
        .as_ref()
        .and_then(|level| Option::<&Il2CppString>::from(level.levelID))
        .is_some_and(|id| id.to_string_lossy().starts_with("custom_level_"))
}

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
    BYPASS_OBSTACLE_MERGING.store(is_custom_level(level), Ordering::Relaxed);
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
