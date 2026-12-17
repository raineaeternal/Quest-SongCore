//! Ports of the self-contained hooks in `src/Hooks`.

use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, Ordering};

use songcore_il2cpp::hook::{Original, Target, install as install_hook};
use songcore_il2cpp::{Object, class, ffi, field, invoke, method};

macro_rules! hook {
    ($name:literal, $namespace:literal, $class:literal, $method:literal, $argc:literal,
     $replacement:ident, $original:ident, $final:literal) => {
        unsafe {
            install_hook(
                $name,
                Target {
                    namespace: $namespace,
                    class: $class,
                    method: $method,
                    argc: $argc,
                },
                $replacement as *const c_void,
                &$original,
                $final,
            )
        }
    };
}

pub fn install() {
    // TelemetryHooks.cpp: every replacement does nothing.
    static SEND_EVENT: Original = Original::new();
    static SEND_APP_LOADING: Original = Original::new();
    static SEND_LEVEL_LOADING: Original = Original::new();
    static SET_DISPATCHER: Original = Original::new();
    hook!(
        c"TelemetryEventSender_SendTelemetryEvent",
        c"BeatGames.Analytics.Events",
        c"TelemetryEventSender",
        c"SendTelemetryEvent",
        6,
        ignore,
        SEND_EVENT,
        false
    );
    hook!(
        c"TelemetryModel_SendAppLoadingEvent",
        c"Analytics.Model",
        c"TelemetryModel",
        c"SendAppLoadingEvent",
        2,
        ignore,
        SEND_APP_LOADING,
        false
    );
    hook!(
        c"TelemetryModel_SendLevelLoadingEvent",
        c"Analytics.Model",
        c"TelemetryModel",
        c"SendLevelLoadingEvent",
        4,
        ignore,
        SEND_LEVEL_LOADING,
        false
    );
    hook!(
        c"TelemetryModel_SetEventDispatcher",
        c"Analytics.Model",
        c"TelemetryModel",
        c"SetEventDispatcher",
        1,
        ignore,
        SET_DISPATCHER,
        false
    );

    hook!(
        c"BeatmapDataTransformHelper_CreateTransformedBeatmapData",
        c"",
        c"BeatmapDataTransformHelper",
        c"CreateTransformedBeatmapData",
        7,
        create_transformed_beatmap_data,
        CREATE_TRANSFORMED_BEATMAP,
        false
    );
    hook!(
        c"BeatmapDataObstaclesMergingTransform_CreateTransformedData",
        c"",
        c"BeatmapDataObstaclesMergingTransform",
        c"CreateTransformedData",
        1,
        create_merged_obstacles,
        CREATE_MERGED_OBSTACLES,
        false
    );
    hook!(
        c"LevelBar_ReleaseCoverOnDestroy",
        c"",
        c"LevelBar",
        c"OnDestroy",
        0,
        level_bar_on_destroy,
        LEVEL_BAR_ON_DESTROY,
        false
    );
    hook!(
        c"AnnotatedBeatmapLevelCollectionCell_RefreshAvailabilityAsync",
        c"",
        c"AnnotatedBeatmapLevelCollectionCell",
        c"RefreshAvailabilityAsync",
        1,
        refresh_availability,
        REFRESH_AVAILABILITY,
        false
    );
    hook!(
        c"BeatmapSaveData_ConvertBeatmapSaveDataPreV2_5_0Inline",
        c"BeatmapSaveDataVersion2_6_0AndEarlier",
        c"BeatmapSaveData",
        c"ConvertBeatmapSaveDataPreV2_5_0Inline",
        0,
        convert_pre_v2_5,
        CONVERT_PRE_V2_5,
        false
    );
    // Final, so it runs after other mods' hooks, as INSTALL_HOOK_ORIG does.
    hook!(
        c"BeatLineManager_HandleNoteWasSpawned",
        c"",
        c"BeatLineManager",
        c"HandleNoteWasSpawned",
        1,
        note_was_spawned,
        NOTE_WAS_SPAWNED,
        true
    );
}

extern "C" fn ignore() {}

static BYPASS_OBSTACLE_MERGING: AtomicBool = AtomicBool::new(false);
static CREATE_TRANSFORMED_BEATMAP: Original = Original::new();
static CREATE_MERGED_OBSTACLES: Original = Original::new();

// `BeatmapKey` is 0x18 bytes, so AArch64 passes it by pointer.
type TransformBeatmap =
    extern "C" fn(Object, *const c_void, Object, Object, Object, Object, bool) -> Object;

fn is_custom_level(level: Object) -> bool {
    let Some(id) = (unsafe { field::<*const u8>(level, c"levelID") }) else {
        return false;
    };
    let id = unsafe { *id };
    if id.is_null() {
        return false;
    }
    // Il2CppString: 16-byte header, i32 length, then UTF-16 characters.
    let prefix = "custom_level_".encode_utf16();
    let length = unsafe { *id.add(16).cast::<i32>() };
    let characters =
        unsafe { std::slice::from_raw_parts(id.add(20).cast::<u16>(), length as usize) };
    length as usize >= prefix.clone().count()
        && characters.iter().copied().zip(prefix).all(|(a, b)| a == b)
}

extern "C" fn create_transformed_beatmap_data(
    data: Object,
    key: *const c_void,
    level: Object,
    modifiers: Object,
    settings: Object,
    environment: Object,
    screen_displacement: bool,
) -> Object {
    BYPASS_OBSTACLE_MERGING.store(is_custom_level(level), Ordering::Relaxed);
    let original: TransformBeatmap = unsafe { CREATE_TRANSFORMED_BEATMAP.get() };
    original(
        data,
        key,
        level,
        modifiers,
        settings,
        environment,
        screen_displacement,
    )
}

extern "C" fn create_merged_obstacles(data: Object) -> Object {
    if BYPASS_OBSTACLE_MERGING.load(Ordering::Relaxed) {
        return data;
    }
    let original: extern "C" fn(Object) -> Object = unsafe { CREATE_MERGED_OBSTACLES.get() };
    original(data)
}

static LEVEL_BAR_ON_DESTROY: Original = Original::new();

/// SetupData releases earlier covers; OnDestroy must release the final request.
extern "C" fn level_bar_on_destroy(this: Object) {
    let original: extern "C" fn(Object) = unsafe { LEVEL_BAR_ON_DESTROY.get() };
    original(this);

    let Some(slot) = (unsafe { field::<Object>(this, c"_beatmapLevel") }) else {
        return;
    };
    let level = unsafe { *slot };
    unsafe { *slot = Object::NULL };
    let Some(media) = (unsafe { field::<Object>(level, c"previewMediaData") }) else {
        return;
    };
    let media = unsafe { *media };
    if media.is_null() {
        return;
    }
    let interface = method(class(c"", c"IPreviewMediaData"), c"UnloadCoverSprite", 0);
    if !interface.is_null() {
        let implementation = unsafe { ffi::sc_virtual_method(media, interface) };
        unsafe { invoke(implementation, media, &mut []) };
    }
}

static REFRESH_AVAILABILITY: Original = Original::new();

/// Hides the download icon on SongCore's packs.
extern "C" fn refresh_availability(this: Object, content_model: Object) {
    let original: extern "C" fn(Object, Object) = unsafe { REFRESH_AVAILABILITY.get() };
    original(this, content_model);

    let Some(pack) = (unsafe { field::<Object>(this, c"_beatmapLevelPack") }) else {
        return;
    };
    if unsafe { ffi::sc_is_instance(*pack, ffi::sc_custom_level_pack_class()) } {
        let set_visible = method(
            class(c"", c"AnnotatedBeatmapLevelCollectionCell"),
            c"SetDownloadIconVisible",
            1,
        );
        let mut visible = false;
        unsafe { invoke(set_visible, this, &mut [(&raw mut visible).cast()]) };
    }
}

static CONVERT_PRE_V2_5: Original = Original::new();
const LEGACY_BPM_EVENT: i32 = 10;
const PLACEHOLDER_EVENT: i32 = 999;

/// Swaps `_type` on every event in `_events` from `from` to `to`.
fn retype_events(save_data: Object, from: i32, to: i32) {
    let Some(list) = (unsafe { field::<Object>(save_data, c"_events") }) else {
        return;
    };
    let list = unsafe { *list };
    let (Some(items), Some(size)) = (unsafe {
        (
            field::<*mut u8>(list, c"_items"),
            field::<i32>(list, c"_size"),
        )
    }) else {
        return;
    };
    // Il2CppArray: 32-byte header, then the element references.
    let elements = unsafe { (*items).add(32).cast::<Object>() };
    for i in 0..unsafe { *size } as usize {
        let event = unsafe { *elements.add(i) };
        if let Some(kind) = unsafe { field::<i32>(event, c"_type") }
            && unsafe { *kind } == from
        {
            unsafe { *kind = to };
        }
    }
}

/// Event 10 was briefly an official BPM change that custom maps reuse for
/// lights, so hide it from the game's conversion and restore it afterwards.
extern "C" fn convert_pre_v2_5(this: Object) {
    retype_events(this, LEGACY_BPM_EVENT, PLACEHOLDER_EVENT);
    let original: extern "C" fn(Object) = unsafe { CONVERT_PRE_V2_5.get() };
    original(this);
    retype_events(this, PLACEHOLDER_EVENT, LEGACY_BPM_EVENT);
}

static NOTE_WAS_SPAWNED: Original = Original::new();

extern "C" fn note_was_spawned(this: Object, note: Object) {
    let (mut custom, mut show) = (false, false);
    unsafe { ffi::sc_note_spawn_lines(&mut custom, &mut show) };
    if !custom || show {
        let original: extern "C" fn(Object, Object) = unsafe { NOTE_WAS_SPAWNED.get() };
        original(this, note);
    }
}
