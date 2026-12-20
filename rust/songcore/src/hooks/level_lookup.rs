//! Answers the game's lookups for custom levels from Rust's own library, and
//! registers the levels it hands out in the game's data cache, so eviction
//! still unloads them.

use bs_cordl::GlobalNamespace::{
    BeatmapLevel, BeatmapLevelDataVersion, BeatmapLevelLoader, BeatmapLevelsModel,
    BeatmapLevelsRepository, IBeatmapLevelData, LoadBeatmapLevelDataResult,
    LoadBeatmapLevelDataResult_ErrorType,
};
use bs_cordl::System::Nullable_1;
use bs_cordl::System::Threading::CancellationToken;
use bs_cordl::System::Threading::Tasks::Task_1;
use log::{error, warn};
use quest_hook::hook;
use quest_hook::libil2cpp::{Gc, Il2CppObject, Il2CppString};

use crate::bridge::sc_custom_level_data;
use crate::hooks::{completed_task, custom_id};
use crate::songs;

pub fn install() {
    install!(
        get_level_by_id,
        get_level,
        level_data_exists,
        load_level_data,
    );
}

const CUSTOM_PREFIX: &str = "custom_level_";

/// The game object of the level with this id.
fn level_object(id: &str) -> Option<Gc<Il2CppObject>> {
    let level = songs::by_id(id)?;
    Some(level.object.object.as_weak())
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

/// The data `level` was loaded with. Null unless it is a custom level.
fn level_data(level: Gc<Il2CppObject>) -> Gc<IBeatmapLevelData> {
    // SAFETY: the shim takes and returns live il2cpp objects, and hands back
    // what the level already held.
    unsafe { sc_custom_level_data(level) }
        .cast()
        .unwrap_or(Gc::null())
}

#[hook("", "BeatmapLevelsRepository", "GetBeatmapLevelById")]
fn get_level_by_id(
    this: &mut BeatmapLevelsRepository,
    level_id: Gc<Il2CppString>,
    ignore_case: bool,
) -> Gc<BeatmapLevel> {
    let result = get_level_by_id.original(this, level_id, ignore_case);
    if !result.is_null() || !custom_id(level_id, CUSTOM_PREFIX) {
        return result;
    }
    level_object(&level_id.to_string_lossy())
        .and_then(|level| level.cast().ok())
        .unwrap_or(result)
}

#[hook("", "BeatmapLevelsModel", "GetBeatmapLevel")]
fn get_level(
    this: &mut BeatmapLevelsModel,
    level_id: Gc<Il2CppString>,
    ignore_case: bool,
) -> Gc<BeatmapLevel> {
    let result = get_level.original(this, level_id, ignore_case);
    if !result.is_null() || !custom_id(level_id, CUSTOM_PREFIX) {
        return result;
    }
    level_object(&level_id.to_string_lossy())
        .and_then(|level| level.cast().ok())
        .unwrap_or(result)
}

#[hook("", "BeatmapLevelsModel", "CheckBeatmapLevelDataExistsAsync")]
fn level_data_exists(
    this: &mut BeatmapLevelsModel,
    level_id: Gc<Il2CppString>,
    version: BeatmapLevelDataVersion,
    token: CancellationToken,
) -> Gc<Task_1<bool>> {
    if custom_id(level_id, CUSTOM_PREFIX) {
        // The C++ answered this on a StartTask worker. The library read is a
        // map lookup, so the answer can go straight back.
        let exists = level_object(&level_id.to_string_lossy())
            .is_some_and(|level| !level_data(level).is_null());
        return completed_task(exists);
    }
    level_data_exists.original(this, level_id, version, token)
}

#[hook("", "BeatmapLevelsModel", "LoadBeatmapLevelDataAsync")]
fn load_level_data(
    this: &mut BeatmapLevelsModel,
    level_id: Gc<Il2CppString>,
    version: BeatmapLevelDataVersion,
    mut token: CancellationToken,
) -> Gc<Task_1<LoadBeatmapLevelDataResult>> {
    if !custom_id(level_id, CUSTOM_PREFIX) {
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

    let Some(object) = level_object(&level_id.to_string_lossy()) else {
        return completed_task(not_found());
    };
    data = level_data(object);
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
