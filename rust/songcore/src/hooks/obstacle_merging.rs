//! Stops the game merging the obstacles of custom levels.

use std::sync::atomic::Ordering::Relaxed;

use bs_cordl::GlobalNamespace::{
    BeatmapKey, BeatmapLevel, EnvironmentInfoSO, GameplayModifiers, IReadonlyBeatmapData,
    PlayerSpecificSettings,
};
use lapiz_rs::affinity_hook;
use lapiz_rs::zenject::DiContainer;
use quest_hook::libil2cpp::Gc;

use crate::CUSTOM_LEVEL_PREFIX;
use crate::hooks::custom_id;
use crate::songs::{RuntimeSongLoader, SongLoader};

pub fn install(container: &mut DiContainer) {
    install_in!(container, create_transformed_beatmap_data, create_merged_obstacles);
}

#[affinity_hook("", "BeatmapDataTransformHelper", "CreateTransformedBeatmapData")]
#[inject(RuntimeSongLoader)]
fn create_transformed_beatmap_data(
    data: Gc<IReadonlyBeatmapData>,
    key: BeatmapKey,
    level: Gc<BeatmapLevel>,
    modifiers: Gc<GameplayModifiers>,
    settings: Gc<PlayerSpecificSettings>,
    environment: Gc<EnvironmentInfoSO>,
    screen_displacement: bool,
) -> Gc<IReadonlyBeatmapData> {
    if let Some(songs) = SongLoader::of(create_transformed_beatmap_data.injected()) {
        let is_custom = level.as_ref().is_some_and(|level| custom_id(level.levelID, CUSTOM_LEVEL_PREFIX));
        songs.keep_obstacles.store(is_custom, Relaxed);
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
#[affinity_hook("", "BeatmapDataObstaclesMergingTransform", "CreateTransformedData", final)]
#[inject(RuntimeSongLoader)]
fn create_merged_obstacles(data: Gc<IReadonlyBeatmapData>) -> Gc<IReadonlyBeatmapData> {
    let songs = SongLoader::of(create_merged_obstacles.injected());
    if songs.is_some_and(|songs| songs.keep_obstacles.load(Relaxed)) {
        return data;
    }
    create_merged_obstacles.original(data)
}
