//! `SongLoadingHooks.cpp`: makes the game load, find, list and play custom levels.
//!
//! The hooks that need the levels inject the `RuntimeSongLoader`. The others only
//! correct what the game does with their arguments.

use std::mem::offset_of;
use std::sync::Arc;

use anyhow::{Context, Result};
use bs_cordl::BGLib::Polyglot::Localization;
use bs_cordl::GlobalNamespace::{
    AudioClipAsyncLoader, BeatmapLevel, BeatmapLevelDataVersion, BeatmapLevelLoader,
    BeatmapLevelPack, BeatmapLevelsEntitlementModel, BeatmapLevelsModel, BeatmapLevelsRepository,
    EntitlementStatus, EnvironmentInfoSO, EnvironmentsListModel, GameplayCoreSceneSetupData,
    IBeatmapLevelData, LevelFilteringNavigationController, LoadBeatmapLevelDataResult,
    LoadBeatmapLevelDataResult_ErrorType, PlatformLeaderboardViewController,
    SelectLevelCategoryViewController_LevelCategory as Category,
};
use bs_cordl::System::Threading::Tasks::Task_1;
use bs_cordl::System::Threading::{CancellationToken, CancellationTokenSource};
use bs_cordl::System::{Nullable_1, Version};
use lapiz_rs::affinity_hook;
use lapiz_rs::coroutine::yield_now;
use lapiz_rs::task::IntoIl2CppTask;
use lapiz_rs::zenject::DiContainer;
use log::{error, info, warn};
use quest_hook::hook;
use quest_hook::libil2cpp::{
    Gc, Il2CppArray, Il2CppObject, Il2CppString, SafePtr, unsafe_impl_value_type,
};
use song_load_rs::text::{escaped_file_url, version_text};

use crate::beatmap::{LevelsModel, LevelsRepository};
use crate::hooks::{completed_task, custom_id};
use crate::runtime::assert_main_thread;
use crate::songs::{CustomLevel, RuntimeSongLoader, SongLoader, SongTask};
use crate::utils::ExceptionText;
use crate::{CUSTOM_LEVEL_PREFIX, CUSTOM_PACK_PREFIX};

pub fn install() {
    install!(
        enable_custom_levels,
        load_all_level_packs,
        level_entitlement,
        pack_entitlement,
        escape_file_path,
        get_version,
        environment_by_serialized_name,
        create_filter_pack,
        keep_search_on_refresh,
        refresh_leaderboard,
    );
}

/// Those that inject the `RuntimeSongLoader`.
pub fn install_app(container: &mut DiContainer) {
    install_in!(
        container,
        level_packs_loaded,
        reload_levels,
        get_level_by_id,
        get_level,
        level_data_exists,
        load_level_data,
        load_beatmap_data,
        load_song,
        level_data_evicted,
    );
}

// The custom levels tab
//
// Re-enables the custom levels tab, which quest ships with off.

// `this` is a `SinglePlayerLevelSelectionFlowCoordinator`. Naming it would
// pull about 150 bs_cordl types into the build for an unused parameter.
#[hook(
    "",
    "SinglePlayerLevelSelectionFlowCoordinator",
    "get_enableCustomLevels"
)]
#[allow(unused_variables)]
fn enable_custom_levels(this: &mut Il2CppObject) -> bool {
    true
}

// The game's repository
//
// Gives the game a separate repository for the levels it shows, so that adding packs
// to it does not change the game's other repositories.

#[hook("", "BeatmapLevelsModel", "LoadAllBeatmapLevelPacks")]
fn load_all_level_packs(this: &mut BeatmapLevelsModel) {
    load_all_level_packs.original(this);

    if let Err(error) = replace_repository(LevelsModel::of(this.into())) {
        error!("Cannot replace the game's levels repository: {error:#}");
    }
}

/// The new repository has only the game's packs, so this adds ours again. A hook of its own,
/// because the game may load its packs before this one is installed, and the hook above must not
/// miss that.
#[affinity_hook("", "BeatmapLevelsModel", "LoadAllBeatmapLevelPacks")]
#[inject(RuntimeSongLoader)]
fn level_packs_loaded(this: &mut BeatmapLevelsModel) {
    level_packs_loaded.original(this);

    // The first refresh shows the packs anyway.
    if let Some(songs) = SongLoader::of(level_packs_loaded.injected())
        && songs.library().is_some()
    {
        songs.update_packs();
    }
}

fn replace_repository(mut model: Gc<LevelsModel>) -> Result<()> {
    let shown = model.repository();
    let shown = shown.as_ref().context("the game made none")?;
    let mut new = LevelsRepository::new()?;
    for pack in shown.packs() {
        new.add_pack(pack)?;
    }
    model.set_repository(new);
    Ok(())
}

// Reloading the custom levels
//
// Answers the game's request to reload the custom levels with SongCore's own
// repository, once the first refresh is done.

/// Final, because it skips the original, see `note_spawn_lines`.
#[affinity_hook("", "BeatmapLevelsModel", "ReloadCustomLevelPackCollectionAsync", final)]
#[inject(RuntimeSongLoader)]
fn reload_levels(
    this: &mut BeatmapLevelsModel,
    token: CancellationToken,
) -> Gc<Task_1<Gc<BeatmapLevelsRepository>>> {
    let Some(songs) = SongLoader::of(reload_levels.injected()) else {
        return reload_levels.original(this, token);
    };
    if !is_loading(&songs) {
        return completed_task(songs.packs.repository.as_gc().type_cast());
    }

    let source = token._source.as_nonnull().map(SafePtr::new);
    let task = async move {
        songs.main.run(loaded(songs.clone(), source)).await??;
        let repository: Gc<BeatmapLevelsRepository> = songs.packs.repository.as_gc().type_cast();
        Ok::<_, lapiz_rs::Error>(repository)
    }
    .into_il2cpp_task();
    match task {
        Ok(task) => task.into(),
        Err(error) => {
            error!("Cannot wait for the levels: {error}");
            Gc::null()
        }
    }
}

/// Whether there are no levels yet, but will be. Later refreshes put theirs in the same
/// repository, and tell the menu.
fn is_loading(songs: &SongLoader) -> bool {
    songs.library().is_none() && songs.is_refreshing()
}

/// Waits for the first levels. Fails with C#'s
/// `OperationCanceledException` if `source`, which a token may not have, cancels.
/// Checks both every frame, on the main thread.
async fn loaded(
    songs: Arc<SongLoader>,
    source: Option<SafePtr<CancellationTokenSource>>,
) -> lapiz_rs::Result<()> {
    // Only there does `yield_now` wait for the next frame.
    assert_main_thread();
    while is_loading(&songs) {
        if let Some(source) = &source {
            let mut token = CancellationToken { _source: source.as_gc() };
            token.ThrowIfCancellationRequested()?;
        }
        yield_now().await;
    }
    Ok(())
}

// Finding levels and their data
//
// Answers the game's lookups for custom levels from Rust's own library, and
// registers the levels it hands out in the game's data cache, so eviction
// still unloads them.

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

/// `id` is not null.
fn find_level(loader: Gc<RuntimeSongLoader>, id: Gc<Il2CppString>) -> Option<Arc<CustomLevel>> {
    SongLoader::of(loader)?.level_by_id(&id.to_string_lossy())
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
    if !result.is_null() || level_id.is_null() {
        return result;
    }
    let level = find_level(get_level_by_id.injected(), level_id);
    level.map_or(result, |level| level.object.as_gc().type_cast())
}

#[affinity_hook("", "BeatmapLevelsModel", "GetBeatmapLevel")]
#[inject(RuntimeSongLoader)]
fn get_level(
    this: &mut BeatmapLevelsModel,
    level_id: Gc<Il2CppString>,
    ignore_case: bool,
) -> Gc<BeatmapLevel> {
    let result = get_level.original(this, level_id, ignore_case);
    if !result.is_null() || level_id.is_null() {
        return result;
    }
    let level = find_level(get_level.injected(), level_id);
    level.map_or(result, |level| level.object.as_gc().type_cast())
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
        // dictionary lookup, so the answer can go straight back.
        let level = find_level(level_data_exists.injected(), level_id);
        return completed_task(level.is_some());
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

// The song of the played level
//
// The game counts who uses a song, and frees it when nobody does. Playing a custom level again would
// count it again, so `songs::SongAudio` gives back what the level already has. It lets go of that
// when the game evicts the level's data.

/// The compiler-generated `MoveNext` target of `GameplayCoreSceneSetupData`'s async method that
/// loads a level to play. `bs_cordl` has no nested generated structs, so this declares what the
/// hook reads.
#[repr(C)]
struct LoadBeatmapData {
    state: i32,
    builder: [usize; 3],
    /// `<>4__this`.
    setup: Gc<GameplayCoreSceneSetupData>,
    locals: [usize; 5],
}
unsafe_impl_value_type!(in quest_hook::libil2cpp for LoadBeatmapData => "" . "GameplayCoreSceneSetupData/<LoadAndTransformBeatmapDataAsync>d__32");

// As bs-cordl's C++ headers have it.
const _: () = assert!(offset_of!(LoadBeatmapData, setup) == 0x20);
const _: () = assert!(size_of::<LoadBeatmapData>() == 0x50);

/// Tells `load_song`, which the original calls, what is about to be played.
#[affinity_hook(
    "",
    "GameplayCoreSceneSetupData/<LoadAndTransformBeatmapDataAsync>d__32",
    "MoveNext"
)]
#[inject(RuntimeSongLoader)]
fn load_beatmap_data(this: &mut LoadBeatmapData) {
    let songs = SongLoader::of(load_beatmap_data.injected());
    // Until the original returns.
    let _loading = songs.as_ref().map(|songs| songs.audio.loading(this.setup));
    load_beatmap_data.original(this);
}

/// Final, because it may skip the original, see `note_spawn_lines`.
#[affinity_hook("", "AudioClipAsyncLoaderExtensions", "LoadSong", final)]
#[inject(RuntimeSongLoader)]
fn load_song(loader: Gc<AudioClipAsyncLoader>, data: Gc<IBeatmapLevelData>) -> Gc<SongTask> {
    let Some(songs) = SongLoader::of(load_song.injected()) else {
        return load_song.original(loader, data);
    };
    let request = songs.audio.request(loader, data).unwrap_or_else(|error| {
        error!("Cannot tell whether the level has its song: {error:#}");
        None
    });
    let Some(request) = request else {
        return load_song.original(loader, data);
    };
    if let Some(task) = request.loaded {
        return task;
    }
    let task = load_song.original(loader, data);
    songs.audio.loaded(data, task);
    task
}

/// The game leaves the data of a custom level loaded, so this unloads it.
#[affinity_hook("", "BeatmapLevelLoader", "HandleItemWillBeRemovedFromCache")]
#[inject(RuntimeSongLoader)]
fn level_data_evicted(
    this: &mut BeatmapLevelLoader,
    level_id: Gc<Il2CppString>,
    data: Gc<IBeatmapLevelData>,
) {
    if let Some(songs) = SongLoader::of(level_data_evicted.injected()) {
        songs.audio.evicted(data);
    }
    level_data_evicted.original(this, level_id, data);

    if custom_id(level_id, CUSTOM_LEVEL_PREFIX)
        && let Some(mut loader) = this._beatmapLevelDataLoader.as_nonnull()
        && let Err(error) = loader.TryUnload(level_id)
    {
        error!("TryUnload threw: {error:?}");
    }
}

// Entitlements
//
// Tells the game every custom level and pack is owned, as the store check
// it would run is ifd out on quest.

#[hook("", "BeatmapLevelsEntitlementModel", "GetLevelEntitlementStatusAsync")]
fn level_entitlement(
    this: &mut BeatmapLevelsEntitlementModel,
    level_id: Gc<Il2CppString>,
    token: CancellationToken,
) -> Gc<Task_1<EntitlementStatus>> {
    if custom_id(level_id, CUSTOM_LEVEL_PREFIX) {
        return completed_task(EntitlementStatus::Owned);
    }
    level_entitlement.original(this, level_id, token)
}

#[hook("", "BeatmapLevelsEntitlementModel", "GetPackEntitlementStatusAsync")]
fn pack_entitlement(
    this: &mut BeatmapLevelsEntitlementModel,
    pack_id: Gc<Il2CppString>,
    token: CancellationToken,
) -> Gc<Task_1<EntitlementStatus>> {
    if custom_id(pack_id, CUSTOM_PACK_PREFIX) {
        return completed_task(EntitlementStatus::Owned);
    }
    pack_entitlement.original(this, pack_id, token)
}

// File URLs
//
// Builds the file URLs the game reads covers, audio and maps from. The
// game's own escaping turns every `/` into `%2f`, and then fails to read the
// file. So this escapes the rest of the same characters, and never calls the
// original.

#[hook("", "FileHelpers", "GetEscapedURLForFilePath")]
fn escape_file_path(file_path: Gc<Il2CppString>) -> Gc<Il2CppString> {
    let path = file_path.as_ref().map_or(&[][..], Il2CppString::as_utf16);
    escaped_file_url(path).map_or(file_path, Il2CppString::new)
}

// The version of a map
//
// Reads the beatmap format version out of Info.dat the way PC SongCore
// does. The game looks for V2 first, so a map declaring both `version` and
// `_version` gets the V2 answer and loads empty. This takes the value of the
// first `version` key instead, and skips the game's parser entirely.
// Port of https://github.com/Kylemc1413/SongCore/commit/4e49cd34448dcbc1f2ea7e56bd4d5b55a5347977

/// The version, or the game's "no version". Never calls the original: the
/// scan already answers every map the game's parser could.
#[hook("", "BeatmapSaveDataHelpers", "GetVersion")]
fn get_version(data: Gc<Il2CppString>) -> Gc<Version> {
    let text = data.as_ref().map_or(&[][..], Il2CppString::as_utf16);
    // It is nearly always at the start, and maps can be large.
    let start = &text[..text.len().min(50)];
    find_version(start).or_else(|| find_version(text)).unwrap_or_else(no_version)
}

fn find_version(text: &[u16]) -> Option<Gc<Version>> {
    let version = String::from_utf16_lossy(version_text(text)?);
    let mut parsed: Gc<Version> = Gc::null();
    match Version::TryParse(Il2CppString::new(version), (&mut parsed).into()) {
        Ok(valid) => valid.then_some(parsed),
        Err(error) => {
            error!("Version.TryParse threw: {error:?}");
            None
        }
    }
}

/// The game's `BeatmapSaveDataHelpers.noVersion`, which is `new Version(0, 0)`.
fn no_version() -> Gc<Version> {
    Version::New_i32_i32_2(0, 0).unwrap_or_else(|error| {
        error!("Version::new threw: {error:?}");
        Gc::null()
    })
}

// Environment names
//
// Finds environments for levels that spell the regular name where the game
// expects the serialized one.

#[hook("", "EnvironmentsListModel", "GetEnvironmentInfoBySerializedName")]
fn environment_by_serialized_name(
    this: &mut EnvironmentsListModel,
    serialized_name: Gc<Il2CppString>,
) -> Gc<EnvironmentInfoSO> {
    let found = environment_by_serialized_name.original(this, serialized_name);
    if !found.is_null() || serialized_name.is_null() {
        return found;
    }

    // This should be a rare case.
    let wanted = serialized_name.to_string_lossy();
    let Some(infos) = this._envInfos.as_ref() else {
        return found;
    };
    for info in infos.as_slice().iter() {
        let name_matches = info
            .as_ref()
            .and_then(|info| info._environmentName.as_ref())
            .is_some_and(|name| name.to_string_lossy() == wanted);
        if name_matches {
            return *info;
        }
    }
    found
}

// Filtering and searching
//
// Keeps level packs and the song search usable for custom levels.

/// The game chokes on a filtered pack built from levels that repeat, so drop
/// the repeats first, sorted by pointer as the C++'s `std::set` did.
#[hook("", "BeatmapLevelPack", "CreateLevelPackForFiltering")]
fn create_filter_pack(levels: Gc<Il2CppArray<Gc<BeatmapLevel>>>) -> Gc<BeatmapLevelPack> {
    let Some(items) = levels.as_ref() else {
        return create_filter_pack.original(levels);
    };
    let mut unique: Vec<Gc<BeatmapLevel>> = items
        .as_slice()
        .iter()
        .copied()
        .filter(|level| !level.is_null())
        .collect();
    unique.sort_unstable_by_key(|level| level.get_pointer());
    unique.dedup_by(|a, b| a.get_pointer() == b.get_pointer());
    if unique.len() != items.len() {
        info!(
            "Filtered levels for uniqueness, had an array of size {}, now {}",
            items.len(),
            unique.len()
        );
    }
    create_filter_pack.original(Il2CppArray::new(unique))
}

/// The original rebuilds the custom songs list and resets the search with
/// it, so capture the filter first and re-apply it after.
#[hook(
    "",
    "LevelFilteringNavigationController",
    "UpdateSecondChildControllerContent"
)]
fn keep_search_on_refresh(this: &mut LevelFilteringNavigationController, level_category: Category) {
    let in_search = matches!(level_category, Category::All | Category::Favorites);
    let mut search_view = this._levelSearchViewController;

    // cancellationTokenSource is only non-null while UpdateCustomSongs runs.
    let mut search = None;
    if in_search && !this._cancellationTokenSource.is_null() && !search_view.is_null() {
        let mut filter = search_view._currentSearchFilter.clone();
        if filter.searchText.is_null() {
            filter.searchText = Il2CppString::new("");
        }
        search = Some(filter);
    }
    // Packs are not initialized yet, so their filters are not either.
    if in_search && this._allBeatmapLevelPacks.is_null() && !search_view.is_null() {
        let favorites = matches!(level_category, Category::Favorites);
        if let Err(error) = search_view.ResetAllFilterSettings(favorites) {
            error!("ResetAllFilterSettings threw: {error:?}");
        }
    }

    keep_search_on_refresh.original(this, level_category);

    if let Some(filter) = &mut search
        && let Err(error) = search_view.Refresh_ByRef1(filter.into())
    {
        error!("Refresh threw: {error:?}");
    }
}

// Leaderboards
//
// Shows why a custom level's leaderboard is empty, instead of the game's
// ifd-out check's silence.

#[hook("", "PlatformLeaderboardViewController", "Refresh")]
fn refresh_leaderboard(
    this: &mut PlatformLeaderboardViewController,
    show_loading_indicator: bool,
    clear: bool,
) {
    if !custom_id(this._beatmapKey.levelId, CUSTOM_LEVEL_PREFIX) {
        refresh_leaderboard.original(this, show_loading_indicator, clear);
        return;
    }
    if let Err(error) = show_not_supported(this) {
        error!("Cannot show that custom levels have no leaderboard: {error:#}");
    }
}

fn show_not_supported(this: &mut PlatformLeaderboardViewController) -> Result<()> {
    this.StopAllCoroutines().exception_text()?;
    this.ClearContent().exception_text()?;
    let key = Il2CppString::new("CUSTOM_LEVELS_LEADERBOARDS_NOT_SUPPORTED");
    let text = Localization::Get(key).exception_text()?;
    if let Some(mut loading) = this._loadingControl.as_nonnull() {
        loading.ShowText(text, false).exception_text()?;
    }
    Ok(())
}
