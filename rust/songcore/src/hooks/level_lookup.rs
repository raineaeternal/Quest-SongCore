//! Answers the game's lookups for custom levels from Rust's own library, and
//! registers the levels it hands out in the game's data cache, so eviction
//! still unloads them.

use std::sync::Arc;

use bs_cordl::GlobalNamespace::{
    BeatmapLevel, BeatmapLevelDataVersion, BeatmapLevelLoader, BeatmapLevelsModel,
    BeatmapLevelsRepository, IBeatmapLevelData, LoadBeatmapLevelDataResult,
    LoadBeatmapLevelDataResult_ErrorType,
};
use bs_cordl::System::Nullable_1;
use bs_cordl::System::Threading::CancellationToken;
use bs_cordl::System::Threading::Tasks::Task_1;
use lapiz_rs::affinity_hook;
use lapiz_rs::zenject::DiContainer;
use log::{error, warn};
use quest_hook::libil2cpp::{Gc, Il2CppString};

use crate::CUSTOM_LEVEL_PREFIX;
use crate::hooks::{completed_task, custom_id};
use crate::songs::{CustomLevel, RuntimeSongLoader, SongLoader};

pub fn install(container: &mut DiContainer) {
    install_in!(
        container,
        get_level_by_id,
        get_level,
        level_data_exists,
        load_level_data,
    );
}

fn custom_level(loader: Gc<RuntimeSongLoader>, id: Gc<Il2CppString>) -> Option<Arc<CustomLevel>> {
    SongLoader::of(loader)?.level_by_id(&id.to_string_lossy())
}

/// Null if there is no such level.
fn level_object(loader: Gc<RuntimeSongLoader>, id: Gc<Il2CppString>) -> Gc<BeatmapLevel> {
    custom_level(loader, id).map(|level| level.object.as_gc()).unwrap_or_default()
}

/// What the game's own repository hands out for a level it does not have.
fn not_found() -> LoadBeatmapLevelDataResult {
    let mut error_type = Nullable_1::<LoadBeatmapLevelDataResult_ErrorType>::default();
    error_type.hasValue = true;
    error_type.value = LoadBeatmapLevelDataResult_ErrorType::BeatmapLevelNotFoundInRepository;
    LoadBeatmapLevelDataResult {
        errorType: error_type,
        beatmapLevelData: Gc::null(),
    }
}

/// Null after logging an error.
fn level_data(level: &CustomLevel) -> Gc<IBeatmapLevelData> {
    level.data().cast().unwrap_or_else(|error| {
        error!("Unexpected level data: {error}");
        Gc::null()
    })
}

#[affinity_hook("", "BeatmapLevelsRepository", "GetBeatmapLevelById")]
#[inject(RuntimeSongLoader)]
fn get_level_by_id(
    this: &mut BeatmapLevelsRepository,
    level_id: Gc<Il2CppString>,
    ignore_case: bool,
) -> Gc<BeatmapLevel> {
    let result = get_level_by_id.original(this, level_id, ignore_case);
    if !result.is_null() || !custom_id(level_id, CUSTOM_LEVEL_PREFIX) {
        return result;
    }
    level_object(get_level_by_id.injected(), level_id)
}

#[affinity_hook("", "BeatmapLevelsModel", "GetBeatmapLevel")]
#[inject(RuntimeSongLoader)]
fn get_level(
    this: &mut BeatmapLevelsModel,
    level_id: Gc<Il2CppString>,
    ignore_case: bool,
) -> Gc<BeatmapLevel> {
    let result = get_level.original(this, level_id, ignore_case);
    if !result.is_null() || !custom_id(level_id, CUSTOM_LEVEL_PREFIX) {
        return result;
    }
    level_object(get_level.injected(), level_id)
}

#[affinity_hook("", "BeatmapLevelsModel", "CheckBeatmapLevelDataExistsAsync")]
#[inject(RuntimeSongLoader)]
fn level_data_exists(
    this: &mut BeatmapLevelsModel,
    level_id: Gc<Il2CppString>,
    version: BeatmapLevelDataVersion,
    token: CancellationToken,
) -> Gc<Task_1<bool>> {
    if custom_id(level_id, CUSTOM_LEVEL_PREFIX) {
        // The C++ answered this on a StartTask worker. The library read is a
        // map lookup, so the answer can go straight back.
        return completed_task(custom_level(level_data_exists.injected(), level_id).is_some());
    }
    level_data_exists.original(this, level_id, version, token)
}

#[affinity_hook("", "BeatmapLevelsModel", "LoadBeatmapLevelDataAsync")]
#[inject(RuntimeSongLoader)]
fn load_level_data(
    this: &mut BeatmapLevelsModel,
    level_id: Gc<Il2CppString>,
    version: BeatmapLevelDataVersion,
    mut token: CancellationToken,
) -> Gc<Task_1<LoadBeatmapLevelDataResult>> {
    if !custom_id(level_id, CUSTOM_LEVEL_PREFIX) {
        return load_level_data.original(this, level_id, version, token);
    }

    let cache = this
        .levelLoader
        .cast::<BeatmapLevelLoader>()
        .ok()
        .map(|loader| loader._loadedBeatmapLevelDataCache);

    if token.get_IsCancellationRequested().unwrap_or_else(|error| {
        error!("get_IsCancellationRequested threw: {error:?}");
        false
    }) {
        return completed_task(not_found());
    }

    // Answer from the game's own cache when it still holds this level.
    let mut data: Gc<IBeatmapLevelData> = Gc::null();
    if let Some(mut cache) = cache {
        match cache.TryGetFromCache(level_id, (&mut data).into()) {
            Ok(found) if found && !data.is_null() => return completed_task(success(data)),
            Ok(_) => {}
            Err(error) => error!("TryGetFromCache threw: {error:?}"),
        }
    }

    let songs = SongLoader::of(load_level_data.injected());
    let level = songs.as_ref().and_then(|songs| songs.level_by_id(&level_id.to_string_lossy()));
    let data = level.as_deref().map(level_data).unwrap_or_default();
    // The game does not wait for this. If the level changed, the menu gets the new one.
    if let (Some(songs), Some(level)) = (songs, level) {
        songs.check_opened(level);
    }
    if data.is_null() {
        return completed_task(not_found());
    }

    // Register it, so the cache's eviction unloads it like any other level.
    match cache {
        Some(mut cache) => {
            if let Err(error) = cache.Add(level_id, data) {
                error!("Adding to the level cache threw: {error:?}");
            }
        }
        None => warn!(
            "Cannot register custom level {} in the game's cache: unsupported level loader",
            level_id.to_string_lossy()
        ),
    }
    completed_task(success(data))
}

/// The success result wrapping `data`.
fn success(data: Gc<IBeatmapLevelData>) -> LoadBeatmapLevelDataResult {
    LoadBeatmapLevelDataResult::Success(data).unwrap_or_else(|error| {
        error!("LoadBeatmapLevelDataResult.Success threw: {error:?}");
        not_found()
    })
}
