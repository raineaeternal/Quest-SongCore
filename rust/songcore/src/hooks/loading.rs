//! `SongLoadingHooks.cpp`: custom levels in the level lists, their data and
//! audio, and fixes to game code that custom levels reach.

use std::cell::Cell;
use std::collections::{BTreeSet, HashMap};
use std::ffi::c_void;
use std::sync::atomic::{AtomicPtr, Ordering};
use std::sync::Mutex;
use std::time::Duration;

use bs_cordl::BGLib::DotnetExtension::Collections::LRUCache_2;
use bs_cordl::BGLib::Polyglot::Localization;
use bs_cordl::GlobalNamespace::{
    AudioClipAsyncLoader, BeatmapLevel, BeatmapLevelDataVersion, BeatmapLevelLoader, BeatmapLevelPack,
    BeatmapLevelsRepository, EntitlementStatus, EnvironmentInfoSO, EnvironmentsListModel,
    FileSystemBeatmapLevelData, GameplayCoreSceneSetupData, IBeatmapLevelData, LevelFilteringNavigationController,
    LoadBeatmapLevelDataResult, LoadBeatmapLevelDataResult_ErrorType, ReferenceCountingCache_2,
    SelectLevelCategoryViewController_LevelCategory,
};
use bs_cordl::System::Nullable_1;
use bs_cordl::System::Threading::Tasks::{Task, TaskCompletionSource_1, Task_1};
use bs_cordl::System::Threading::{CancellationToken, CancellationTokenSource};
use bs_cordl::System::Version;
use bs_cordl::UnityEngine::AudioClip;
use quest_hook::hook;
use quest_hook::libil2cpp::{ByRef, ByRefMut, Gc, Il2CppArray, Il2CppClass, Il2CppObject, Il2CppString, SafePtr};
use songcore_core::util::{self, Any};
use songcore_core::{CUSTOM_LEVEL_PACK_PREFIX, songs};
use log::{error, info, warn};

use super::raw_hook;

pub fn install() {
    install!(
        get_enable_custom_levels,
        load_song,
        load_all_beatmap_level_packs,
        handle_item_will_be_removed_from_cache,
        get_level_entitlement_status_async,
        get_pack_entitlement_status_async,
        reload_custom_level_pack_collection_async,
        get_escaped_url_for_file_path,
        load_beatmap_level_data_async,
        check_beatmap_level_data_exists_async,
        get_beatmap_level_by_id,
        get_beatmap_level,
        create_level_pack_for_filtering,
        leaderboard_refresh,
        update_second_child_controller_content,
        get_environment_info_by_serialized_name,
        get_version,
    );
    install_gameplay_load_move_next();
}

fn custom_id(id: Gc<Il2CppString>) -> bool {
    util::custom_level_utf16(id)
}

fn starts_with(id: Gc<Il2CppString>, prefix: &str) -> bool {
    id.as_ref().is_some_and(|id| {
        let prefix: Vec<u16> = prefix.encode_utf16().collect();
        id.as_utf16().starts_with(&prefix)
    })
}

fn is_cancelled(token: &CancellationToken) -> bool {
    is_cancellation_requested(token._source)
}

fn is_cancellation_requested(mut source: Gc<CancellationTokenSource>) -> bool {
    source.as_mut().is_some_and(|source| {
        source.get_IsCancellationRequested().unwrap_or_else(|error| {
            error!("CancellationTokenSource.get_IsCancellationRequested threw: {error:?}");
            false
        })
    })
}

// The custom songs tab is off on Quest.
#[hook("", "SinglePlayerLevelSelectionFlowCoordinator", "get_enableCustomLevels")]
#[allow(unused_variables)]
fn get_enable_custom_levels(this: &mut Il2CppObject) -> bool {
    true
}

type SongAudioTask = Task_1<Gc<AudioClip>>;

// The level LRU erases entries. The LRU and the cache own the managed
// objects; this records identity only and never keeps them alive. A
// loader-cache hit may belong only to a menu request, so this level's own
// acquisition is tracked to reuse its reference on revisits and release it
// once on eviction.
static LEVEL_AUDIO_REQUESTS: Mutex<Option<HashMap<usize, usize>>> = Mutex::new(None);

fn audio_requests<R>(f: impl FnOnce(&mut HashMap<usize, usize>) -> R) -> R {
    f(LEVEL_AUDIO_REQUESTS.lock().expect("the audio requests lock is never poisoned").get_or_insert_with(HashMap::new))
}

thread_local! {
    static GAMEPLAY_AUDIO_CONTEXT: Cell<*mut GameplayCoreSceneSetupData> = const { Cell::new(std::ptr::null_mut()) };
}

static GAMEPLAY_LOAD_MOVE_NEXT: AtomicPtr<c_void> = AtomicPtr::new(std::ptr::null_mut());

type MoveNext = extern "C" fn(*mut Il2CppObject, *const c_void);

/// Lets `LoadSong` find the gameplay setup during this async resume, and
/// restores the previous context when `MoveNext` returns.
extern "C" fn gameplay_load_move_next(this: *mut Il2CppObject, method: *const c_void) {
    let owner = songcore_il2cpp::get_object(songcore_il2cpp::Object(this.cast()), c"<>4__this");
    let previous = GAMEPLAY_AUDIO_CONTEXT.replace(owner.0.cast());
    let original = GAMEPLAY_LOAD_MOVE_NEXT.load(Ordering::Acquire);
    if !original.is_null() {
        // SAFETY: the trampoline has `MoveNext`'s signature.
        let original = unsafe { std::mem::transmute::<*mut c_void, MoveNext>(original) };
        original(this, method);
    }
    GAMEPLAY_AUDIO_CONTEXT.set(previous);
}

fn install_gameplay_load_move_next() {
    let method = Il2CppClass::find("", "GameplayCoreSceneSetupData").and_then(|class| {
        class
            .nested_types()
            .iter()
            .find(|nested| nested.name().starts_with("<LoadAndTransformBeatmapDataAsync>d__"))?
            .methods()
            .iter()
            .find(|method| method.name() == "MoveNext" && method.parameters().is_empty())
            .copied()
    });
    let replacement = gameplay_load_move_next as MoveNext as *mut c_void;
    if let Some(original) = raw_hook("gameplay_load_move_next", method, replacement, false) {
        GAMEPLAY_LOAD_MOVE_NEXT.store(original, Ordering::Release);
    }
}

fn class_is(object: Gc<Any>, namespace: &std::ffi::CStr, name: &std::ffi::CStr) -> bool {
    let class = songcore_il2cpp::class(namespace, name);
    unsafe { songcore_il2cpp::ffi::sc_is_instance(songcore_il2cpp::Object(object.get_pointer().cast_mut().cast()), class) }
}

/// The level data the gameplay setup's level loader cached for `level_id`.
fn cached_level_data(levels_model: Gc<Any>, level_id: Gc<Il2CppString>) -> Option<Gc<IBeatmapLevelData>> {
    let mut model = util::cast::<_, bs_cordl::GlobalNamespace::BeatmapLevelsModel>(levels_model);
    let level_loader: Gc<Any> = util::cast(model.as_mut()?.levelLoader);
    if !class_is(level_loader, c"", c"BeatmapLevelLoader") {
        return None;
    }
    let mut level_loader = util::cast::<_, BeatmapLevelLoader>(level_loader);
    let mut cache = level_loader.as_mut()?._loadedBeatmapLevelDataCache;
    let cache = cache.as_mut()?;
    let mut data = Gc::<IBeatmapLevelData>::null();
    cache.TryGetFromCache(level_id, ByRefMut::new(&mut data)).ok()?.then_some(data)
}

#[hook("", "AudioClipAsyncLoaderExtensions", "LoadSong")]
fn load_song(loader: Gc<AudioClipAsyncLoader>, data: Gc<IBeatmapLevelData>) -> Gc<SongAudioTask> {
    let context = GAMEPLAY_AUDIO_CONTEXT.get();
    let Some(setup) = (unsafe { context.as_mut() }) else {
        return load_song.original(loader, data);
    };
    let level_id = setup.beatmapLevel.as_ref().map(|level| level.levelID).unwrap_or_default();
    let setup_data: Gc<IBeatmapLevelData> = util::cast(setup._beatmapLevelData_k__BackingField);
    // Does the level cache hold this gameplay data? Then the cached task may
    // be returned instead of loading again.
    let cached_gameplay = loader.get_pointer() == setup._audioClipAsyncLoader.get_pointer()
        && data.get_pointer() == setup_data.get_pointer()
        && custom_id(level_id)
        && cached_level_data(util::cast(setup._beatmapLevelsModel), level_id)
            .is_some_and(|cached| cached.get_pointer() == data.get_pointer());
    if !cached_gameplay {
        return load_song.original(loader, data);
    }
    // The state machine acquires the song once per resume. Nested or menu
    // work after that keeps the original reference counting.
    GAMEPLAY_AUDIO_CONTEXT.set(std::ptr::null_mut());

    if !class_is(util::cast(data), c"", c"FileSystemBeatmapLevelData") {
        return load_song.original(loader, data);
    }
    let mut file_data = util::cast::<_, FileSystemBeatmapLevelData>(data);
    let mut loader_object = loader;
    let (Some(file_data), Some(loader_ref)) = (file_data.as_mut(), loader_object.as_mut()) else {
        return load_song.original(loader, data);
    };
    let Ok(key) = loader_ref.GetCacheKey_Il2CppString1(file_data._audioClipPath) else {
        return load_song.original(loader, data);
    };
    let mut cache = util::cast::<_, ReferenceCountingCache_2<i32, Gc<SongAudioTask>>>(loader_ref._cache);

    let data_key = data.get_pointer() as usize;
    let owned = audio_requests(|requests| requests.get(&data_key).copied());
    if let (Some(owned), Some(cache)) = (owned, cache.as_mut()) {
        let mut task = Gc::<SongAudioTask>::null();
        let found = cache.TryGet(key, ByRefMut::new(&mut task)).unwrap_or(false);
        if found && task.get_pointer() as usize == owned && cache.GetReferenceCount(key).unwrap_or(0) > 0 {
            return task;
        }
    }
    let task = load_song.original(loader, data);
    if !task.is_null() {
        audio_requests(|requests| requests.insert(data_key, task.get_pointer() as usize));
    }
    task
}

// SongCore adds its packs to the game's repository of all loaded levels.
#[hook("", "BeatmapLevelsModel", "LoadAllBeatmapLevelPacks")]
fn load_all_beatmap_level_packs(this: &mut bs_cordl::GlobalNamespace::BeatmapLevelsModel) {
    load_all_beatmap_level_packs.original(this);
    songs::set_all_loaded_repository(this._allLoadedBeatmapLevelsRepository);
}

// Makes sure a custom level's data is fully unloaded.
#[hook("", "BeatmapLevelLoader", "HandleItemWillBeRemovedFromCache")]
fn handle_item_will_be_removed_from_cache(
    this: &mut BeatmapLevelLoader,
    beatmap_level_id: Gc<Il2CppString>,
    beatmap_level: Gc<IBeatmapLevelData>,
) {
    audio_requests(|requests| requests.remove(&(beatmap_level.get_pointer() as usize)));
    handle_item_will_be_removed_from_cache.original(this, beatmap_level_id, beatmap_level);
    if custom_id(beatmap_level_id)
        && let Some(loader) = this._beatmapLevelDataLoader.as_mut()
    {
        let _ = loader.TryUnload(beatmap_level_id);
    }
}

fn owned() -> Gc<Task_1<EntitlementStatus>> {
    Task::FromResult(EntitlementStatus::Owned).unwrap_or_default()
}

// Not compiled in on Quest: custom levels and packs are owned.
#[hook("", "BeatmapLevelsEntitlementModel", "GetLevelEntitlementStatusAsync")]
fn get_level_entitlement_status_async(
    this: &mut Il2CppObject,
    level_id: Gc<Il2CppString>,
    token: CancellationToken,
) -> Gc<Task_1<EntitlementStatus>> {
    if custom_id(level_id) {
        return owned();
    }
    get_level_entitlement_status_async.original(this, level_id, token)
}

#[hook("", "BeatmapLevelsEntitlementModel", "GetPackEntitlementStatusAsync")]
fn get_pack_entitlement_status_async(
    this: &mut Il2CppObject,
    level_pack_id: Gc<Il2CppString>,
    token: CancellationToken,
) -> Gc<Task_1<EntitlementStatus>> {
    if starts_with(level_pack_id, CUSTOM_LEVEL_PACK_PREFIX) {
        return owned();
    }
    get_pack_entitlement_status_async.original(this, level_pack_id, token)
}

/// A task that `run` completes on an attached thread.
fn start_task<T>(run: impl FnOnce() -> T + Send + 'static) -> Gc<Task_1<T>>
where
    T: quest_hook::libil2cpp::Type + quest_hook::libil2cpp::Argument + quest_hook::libil2cpp::Returned + Send + 'static,
    for<'a> T: quest_hook::libil2cpp::Type<Held<'a> = T>,
{
    let Some(source) = TaskCompletionSource_1::<T>::New_0().ok().filter(|source| !source.is_null()) else {
        return Gc::null();
    };
    let mut source_object = source;
    let task = source_object.as_mut().and_then(|source| source.get_Task().ok()).unwrap_or_default();
    let source = SafePtr::new(source);
    quest_hook::libil2cpp::thread::spawn_attached(move || {
        let result = run();
        let mut source = source.as_weak();
        if let Some(source) = source.as_mut() {
            let _ = source.TrySetResult(result);
        }
    });
    task
}

#[hook("", "BeatmapLevelsModel", "ReloadCustomLevelPackCollectionAsync")]
fn reload_custom_level_pack_collection_async(
    this: &mut Il2CppObject,
    token: CancellationToken,
) -> Gc<Task_1<Gc<BeatmapLevelsRepository>>> {
    let _ = this;
    if songs::are_songs_loaded() && !songs::are_songs_refreshing() {
        let repository = songs::instance().map(|songs| songs.repository()).unwrap_or_default();
        return Task::FromResult(repository).unwrap_or_default();
    }
    // Make the player wait while songs load or refresh.
    let source: Option<SafePtr<CancellationTokenSource>> = (!token._source.is_null()).then(|| SafePtr::new(token._source));
    start_task(move || {
        let cancelled = || {
            source
                .as_ref()
                .is_some_and(|source| is_cancellation_requested(source.as_weak()))
        };
        while songs::are_songs_refreshing() && !cancelled() {
            std::thread::sleep(Duration::from_millis(100));
        }
        songs::instance().map(|songs| songs.repository()).unwrap_or_default()
    })
}

#[hook("", "FileHelpers", "GetEscapedURLForFilePath")]
fn get_escaped_url_for_file_path(file_path: Gc<Il2CppString>) -> Gc<Il2CppString> {
    let Some(path) = file_path.as_ref() else {
        return util::string("file://");
    };
    match song_load_rs::text::escaped_file_url(path.as_utf16()) {
        Some(url) => util::string(&url),
        None => file_path,
    }
}

fn result_task(result: LoadBeatmapLevelDataResult) -> Gc<Task_1<LoadBeatmapLevelDataResult>> {
    Task::FromResult(result).unwrap_or_default()
}

// SongCore already parsed custom data. It goes into the game's bounded level
// cache, so eviction calls UnloadSong and balances the gameplay audio load.
// The LRU is used on the calling thread rather than a worker.
#[hook("", "BeatmapLevelsModel", "LoadBeatmapLevelDataAsync")]
fn load_beatmap_level_data_async(
    this: &mut bs_cordl::GlobalNamespace::BeatmapLevelsModel,
    level_id: Gc<Il2CppString>,
    version: BeatmapLevelDataVersion,
    token: CancellationToken,
) -> Gc<Task_1<LoadBeatmapLevelDataResult>> {
    if !custom_id(level_id) {
        return load_beatmap_level_data_async.original(this, level_id, version, token);
    }
    let error = || {
        // SAFETY: an all-zero `Nullable<ErrorType>` is a valid empty value.
        let mut error_type: Nullable_1<LoadBeatmapLevelDataResult_ErrorType> = unsafe { std::mem::zeroed() };
        error_type.hasValue = true;
        error_type.value = LoadBeatmapLevelDataResult_ErrorType::BeatmapLevelNotFoundInRepository;
        LoadBeatmapLevelDataResult { errorType: error_type, beatmapLevelData: Gc::null() }
    };
    let success = |data| LoadBeatmapLevelDataResult::Success(data).unwrap_or_else(|_| error());
    if is_cancelled(&token) {
        return result_task(error());
    }

    let level_loader: Gc<Any> = util::cast(this.levelLoader);
    let mut cache: Gc<LRUCache_2<Gc<Il2CppString>, Gc<IBeatmapLevelData>>> = Gc::null();
    if class_is(level_loader, c"", c"BeatmapLevelLoader") {
        let mut loader = util::cast::<_, BeatmapLevelLoader>(level_loader);
        if let Some(loader) = loader.as_mut() {
            cache = loader._loadedBeatmapLevelDataCache;
        }
    }
    if let Some(cache) = cache.as_mut() {
        let mut data = Gc::<IBeatmapLevelData>::null();
        if cache.TryGetFromCache(level_id, ByRefMut::new(&mut data)).unwrap_or(false) && !data.is_null() {
            return result_task(success(data));
        }
    }

    let id = util::read_or_empty(level_id);
    let data: Gc<IBeatmapLevelData> = songs::level_by_id(&id)
        .map(|level| util::cast(level.level_data.as_weak()))
        .unwrap_or_default();
    if data.is_null() {
        return result_task(error());
    }
    match cache.as_mut() {
        Some(cache) => {
            let _ = cache.Add(level_id, data);
        }
        None => warn!("Cannot register custom level {id} in the game's cache: unsupported level loader"),
    }
    result_task(success(data))
}

#[hook("", "BeatmapLevelsModel", "CheckBeatmapLevelDataExistsAsync")]
fn check_beatmap_level_data_exists_async(
    this: &mut Il2CppObject,
    level_id: Gc<Il2CppString>,
    version: BeatmapLevelDataVersion,
    token: CancellationToken,
) -> Gc<Task_1<bool>> {
    if !custom_id(level_id) {
        return check_beatmap_level_data_exists_async.original(this, level_id, version, token);
    }
    let id = util::read_or_empty(level_id);
    start_task(move || songs::level_by_id(&id).is_some_and(|level| !level.level_data.as_weak().is_null()))
}

fn custom_level_object(level_id: Gc<Il2CppString>) -> Gc<BeatmapLevel> {
    songs::level_by_id(&util::read_or_empty(level_id))
        .map(|level| level.level())
        .unwrap_or_default()
}

// Falls back to SongCore when the original finds nothing.
#[hook("", "BeatmapLevelsRepository", "GetBeatmapLevelById")]
fn get_beatmap_level_by_id(this: &mut Il2CppObject, level_id: Gc<Il2CppString>, ignore_case: bool) -> Gc<BeatmapLevel> {
    let result = get_beatmap_level_by_id.original(this, level_id, ignore_case);
    if result.is_null() && custom_id(level_id) {
        return custom_level_object(level_id);
    }
    result
}

#[hook("", "BeatmapLevelsModel", "GetBeatmapLevel")]
fn get_beatmap_level(this: &mut Il2CppObject, level_id: Gc<Il2CppString>, ignore_case: bool) -> Gc<BeatmapLevel> {
    let result = get_beatmap_level.original(this, level_id, ignore_case);
    if result.is_null() && custom_id(level_id) {
        return custom_level_object(level_id);
    }
    result
}

// The input array can have duplicates. C++ removed them through a
// `std::set`, so the levels come out ordered by address.
#[hook("", "BeatmapLevelPack", "CreateLevelPackForFiltering")]
fn create_level_pack_for_filtering(levels: Gc<Il2CppArray<Gc<BeatmapLevel>>>) -> Gc<BeatmapLevelPack> {
    let all = util::elements(levels);
    let unique: BTreeSet<usize> = all.iter().map(|level| level.get_pointer() as usize).collect();
    let unique_levels = Il2CppArray::new(unique.iter().map(|&level| Gc::<BeatmapLevel>::new(level as *mut _)));
    info!(
        "Filtered levels for uniqueness, had an array of size {}, now {}",
        all.len(),
        unique.len()
    );
    create_level_pack_for_filtering.original(unique_levels)
}

// The game does not show this message on Quest.
#[hook("", "PlatformLeaderboardViewController", "Refresh")]
fn leaderboard_refresh(
    this: &mut bs_cordl::GlobalNamespace::PlatformLeaderboardViewController,
    show_loading_indicator: bool,
    clear: bool,
) {
    if !custom_id(this._beatmapKey.levelId) {
        return leaderboard_refresh.original(this, show_loading_indicator, clear);
    }
    if let Err(error) = this.StopAllCoroutines() {
        error!("PlatformLeaderboardViewController.StopAllCoroutines threw: {error:?}");
    }
    if let Err(error) = this.ClearContent() {
        error!("PlatformLeaderboardViewController.ClearContent threw: {error:?}");
    }
    let text = Localization::Get(util::string("CUSTOM_LEVELS_LEADERBOARDS_NOT_SUPPORTED")).unwrap_or_else(|error| {
        error!("Localization.Get threw: {error:?}");
        Gc::null()
    });
    if let Some(loading_control) = this._loadingControl.as_mut()
        && let Err(error) = loading_control.ShowText(text, false)
    {
        error!("LoadingControl.ShowText threw: {error:?}");
    }
}

// Keeps the level search and filters through a refresh.
#[hook("", "LevelFilteringNavigationController", "UpdateSecondChildControllerContent")]
fn update_second_child_controller_content(
    this: &mut LevelFilteringNavigationController,
    level_category: SelectLevelCategoryViewController_LevelCategory,
) {
    let favorites = matches!(level_category, SelectLevelCategoryViewController_LevelCategory::Favorites);
    let in_search = favorites || matches!(level_category, SelectLevelCategoryViewController_LevelCategory::All);
    let mut search_filter = None;
    // Only UpdateCustomSongs sets the cancellation token source.
    if in_search && !this._cancellationTokenSource.is_null()
        && let Some(search) = this._levelSearchViewController.as_ref()
    {
        let mut filter = util::copy(&search._currentSearchFilter);
        if filter.searchText.is_null() {
            filter.searchText = util::string("");
        }
        search_filter = Some(filter);
    }
    // Filters are not set up until the packs are.
    if in_search
        && this._allBeatmapLevelPacks.is_null()
        && let Some(search) = this._levelSearchViewController.as_mut()
    {
        let _ = search.ResetAllFilterSettings(favorites);
    }

    update_second_child_controller_content.original(this, level_category);

    if let (Some(mut filter), Some(search)) = (search_filter, this._levelSearchViewController.as_mut()) {
        let _ = search.Refresh_ByRef1(ByRef::new(&mut filter));
    }
}

// Levels that name an environment by its name rather than its serialized name.
#[hook("", "EnvironmentsListModel", "GetEnvironmentInfoBySerializedName")]
fn get_environment_info_by_serialized_name(
    this: &mut EnvironmentsListModel,
    serialized_name: Gc<Il2CppString>,
) -> Gc<EnvironmentInfoSO> {
    let mut result = get_environment_info_by_serialized_name.original(this, serialized_name);
    if result.is_null() {
        let name = serialized_name.as_ref().map(|name| name.as_utf16().to_vec());
        for environment in util::elements(this._envInfos) {
            let environment_name = environment
                .as_ref()
                .and_then(|environment| environment._environmentName.as_ref())
                .map(|name| name.as_utf16().to_vec());
            if !environment.is_null() && environment_name == name {
                result = environment;
            }
        }
    }
    result
}

fn try_get_beatmap_version(span: &[u16]) -> Option<Gc<Version>> {
    let text = song_load_rs::text::version_text(span)?;
    let mut version = Gc::<Version>::null();
    let text = Il2CppString::new(String::from_utf16_lossy(text));
    Version::TryParse(text, ByRefMut::new(&mut version)).ok()?.then_some(version)
}

// Looks for the V3 key first, so maps with both `version` and `_version`
// load, and reads less of the file.
#[hook("", "BeatmapSaveDataHelpers", "GetVersion")]
fn get_version(data: Gc<Il2CppString>) -> Gc<Version> {
    let version = data.as_ref().and_then(|data| {
        let span = data.as_utf16();
        try_get_beatmap_version(&span[..span.len().min(50)]).or_else(|| try_get_beatmap_version(span))
    });
    version.unwrap_or_else(|| {
        let class = songcore_il2cpp::class(c"", c"BeatmapSaveDataHelpers");
        Gc::new(songcore_il2cpp::get_static_object(class, c"noVersion").0.cast())
    })
}
