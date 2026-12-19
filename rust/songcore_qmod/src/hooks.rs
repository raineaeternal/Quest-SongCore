//! The self-contained hooks. The rest are in `cpp/src/Hooks`.
//!
//! `bs_cordl` types appear only where a hook reads something. Arguments that
//! are only forwarded and are classes, strings or arrays are `Il2CppObject`,
//! which quest-hook's signature check accepts for them.
// Parameter counts come from the game's methods.
#![allow(clippy::too_many_arguments)]

use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, AtomicPtr, Ordering};

use bs_cordl::BeatmapSaveDataVersion2_6_0AndEarlier::{BeatmapSaveData, EventData};
use bs_cordl::GlobalNamespace::{
    AnnotatedBeatmapLevelCollectionCell, BeatmapKey, BeatmapLevel,
    BeatmapObjectSpawnMovementData_NoteJumpValueType, IEntitlementModel, IReadonlyBeatmapData,
    LevelBar, SaberManager, SaberManager_InitData, SaberType, VariableMovementDataProvider,
};
use bs_cordl::UnityEngine::{Mathf, Vector3};
use flamingo_rs::{HookBuilder, HookName, Instruction};
use quest_hook::hook;
use quest_hook::libil2cpp::{Gc, Il2CppClass, Il2CppObject, Il2CppString, WrapRaw, write_barrier};

use crate::bridge::{
    log_error, log_info, sc_is_custom_level_pack, sc_note_spawn_lines, sc_one_saber_override,
};

type AnyObject = Gc<Il2CppObject>;

macro_rules! install {
    ($($hook:ident),* $(,)?) => {$(
        // SAFETY: called once, from the mod's load, before the game runs the
        // hooked methods.
        match $hook.install() {
            Ok(_) => log_info(concat!("Installed Rust hook ", stringify!($hook))),
            Err(error) => log_error(&format!(
                "Failed to install Rust hook {}: {error}",
                stringify!($hook)
            )),
        }
    )*};
}

pub fn install() {
    install!(
        send_telemetry_event,
        send_app_loading_event,
        send_level_loading_event,
        set_event_dispatcher,
        create_transformed_beatmap_data,
        create_merged_obstacles,
        level_bar_on_destroy,
        refresh_availability,
        convert_pre_v2_5,
        saber_manager_start,
        movement_manual_update,
    );
    install_note_was_spawned();
}

// Telemetry: every replacement does nothing. `#[hook]` only treats a
// parameter as the receiver when it is named `this`, hence the `allow`s.

#[hook(
    "BeatGames.Analytics.Events",
    "TelemetryEventSender",
    "SendTelemetryEvent"
)]
#[allow(unused_variables)]
fn send_telemetry_event(
    this: &mut Il2CppObject,
    _event_name: AnyObject,
    _event_family: AnyObject,
    _string_value: AnyObject,
    _int_value: i32,
    _duration_ms: i32,
    _tags: AnyObject,
) {
}

#[hook("Analytics.Model", "TelemetryModel", "SendAppLoadingEvent")]
#[allow(unused_variables)]
fn send_app_loading_event(this: &mut Il2CppObject, _event_name: AnyObject, _duration_ms: i32) {}

#[hook("Analytics.Model", "TelemetryModel", "SendLevelLoadingEvent")]
#[allow(unused_variables)]
fn send_level_loading_event(
    this: &mut Il2CppObject,
    _event_name: AnyObject,
    _level_key: AnyObject,
    _duration_ms: i32,
    _int_value: i32,
) {
}

#[hook("Analytics.Model", "TelemetryModel", "SetEventDispatcher")]
#[allow(unused_variables)]
fn set_event_dispatcher(this: &mut Il2CppObject, _dispatcher: AnyObject) {}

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
    modifiers: AnyObject,
    settings: AnyObject,
    environment: AnyObject,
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

/// SetupData releases earlier covers; OnDestroy must release the final request.
#[hook("", "LevelBar", "OnDestroy")]
fn level_bar_on_destroy(this: &mut LevelBar) {
    level_bar_on_destroy.original(this);

    let level = std::mem::replace(&mut this._beatmapLevel, Gc::null());
    let Some(level) = level.as_ref() else {
        return;
    };
    let mut media = level.previewMediaData;
    let media = AnyObject::new(media.get_pointer_mut().cast());
    if let Some(media) = Option::<&mut Il2CppObject>::from(media) {
        unload_cover_sprite(media);
    }
}

/// Calls `IPreviewMediaData.UnloadCoverSprite` on `media`. It goes through the
/// interface's vtable slot, so an explicit implementation is found too.
fn unload_cover_sprite(media: &mut Il2CppObject) {
    let implementation = Il2CppClass::find("", "IPreviewMediaData").and_then(|interface| {
        let declared = interface
            .methods()
            .iter()
            .find(|method| method.name() == "UnloadCoverSprite")?;
        media
            .class()
            .find_method_by_vtable(interface, declared.slot())
    });
    let Some(implementation) = implementation else {
        log_error("Failed to find UnloadCoverSprite");
        return;
    };
    // SAFETY: it takes no arguments and returns void.
    if let Err(error) = unsafe { implementation.invoke_unchecked::<_, _, (), 0>(media, ()) } {
        log_error(&format!("UnloadCoverSprite threw: {error:?}"));
    }
}

/// Hides the download icon on SongCore's packs.
#[hook("", "AnnotatedBeatmapLevelCollectionCell", "RefreshAvailabilityAsync")]
fn refresh_availability(
    this: &mut AnnotatedBeatmapLevelCollectionCell,
    entitlement_model: Gc<IEntitlementModel>,
) {
    refresh_availability.original(this, entitlement_model);

    let mut pack = this._beatmapLevelPack;
    // SAFETY: `pack` is null or a live object.
    if unsafe { sc_is_custom_level_pack(pack.get_pointer_mut().cast()) }
        && let Err(error) = this.SetDownloadIconVisible(false)
    {
        log_error(&format!("SetDownloadIconVisible failed: {error:?}"));
    }
}

const LEGACY_BPM_EVENT: i32 = 10;
const PLACEHOLDER_EVENT: i32 = 999;

/// Swaps `_type` on every event in `_events` from `from` to `to`.
fn retype_events(save_data: &mut BeatmapSaveData, from: i32, to: i32) {
    let Some(list) = save_data._events.as_ref() else {
        return;
    };
    let Some(items) = list._items.as_ref() else {
        return;
    };
    for &event in items.as_slice().iter().take(list._size as usize) {
        let Some(event) = Option::<&mut EventData>::from(event) else {
            continue;
        };
        // `BeatmapEventType` is an `int` enum.
        let kind = (&raw mut event._type).cast::<i32>();
        // SAFETY: `kind` points at the live event's `_type` field.
        unsafe {
            if *kind == from {
                *kind = to;
            }
        }
    }
}

/// Event 10 was briefly an official BPM change that custom maps reuse for
/// lights, so hide it from the game's conversion and restore it afterwards.
#[hook(
    "BeatmapSaveDataVersion2_6_0AndEarlier",
    "BeatmapSaveData",
    "ConvertBeatmapSaveDataPreV2_5_0Inline"
)]
fn convert_pre_v2_5(this: &mut BeatmapSaveData) {
    retype_events(this, LEGACY_BPM_EVENT, PLACEHOLDER_EVENT);
    convert_pre_v2_5.original(this);
    retype_events(this, PLACEHOLDER_EVENT, LEGACY_BPM_EVENT);
}

/// Applies a map's one saber override before the sabers are set up.
#[hook("", "SaberManager", "Start")]
fn saber_manager_start(this: &mut SaberManager) {
    let mut one_saber = false;
    // SAFETY: the out-pointer is valid for the call.
    if unsafe { sc_one_saber_override(&mut one_saber) }
        && let Some(current) = this._initData.as_ref()
    {
        #[allow(clippy::needless_match)] // `SaberType` is not `Copy`
        let saber_type = match current.oneSaberType {
            SaberType::SaberA => SaberType::SaberA,
            SaberType::SaberB => SaberType::SaberB,
        };
        match SaberManager_InitData::New(one_saber, saber_type) {
            Ok(data) => {
                this._initData = data;
                write_barrier(&mut this._initData);
            }
            Err(error) => log_error(&format!("SaberManager.InitData failed: {error:?}")),
        }
    }
    saber_manager_start.original(this);
}

/// The game's method, except that a negative jump speed stays negative.
#[hook("", "VariableMovementDataProvider", "ManualUpdate")]
fn movement_manual_update(this: &mut VariableMovementDataProvider, song_time: f32) {
    const MIN_SPEED: f32 = VariableMovementDataProvider::kMinNoteJumpMovementSpeed;

    let initial = this._initNoteJumpMovementSpeed;
    let Ok(relative) = this._relativeNoteJumpSpeedInterpolation.GetValue(song_time) else {
        return movement_manual_update.original(this, song_time);
    };
    let speed = initial + relative;
    let target = if initial > 0.0 {
        speed.max(MIN_SPEED)
    } else {
        speed.min(-MIN_SPEED)
    };
    let Ok(unchanged) = Mathf::Approximately(this._prevNoteJumpMovementSpeed, target) else {
        return movement_manual_update.original(this, song_time);
    };

    this._targetNoteJumpMovementSpeed = target;
    this._wasUpdatedThisFrame_k__BackingField = !unchanged;
    if unchanged {
        return;
    }
    this._prevNoteJumpMovementSpeed = this._noteJumpMovementSpeed;
    this._noteJumpMovementSpeed = target;
    if matches!(
        this._noteJumpValueType,
        BeatmapObjectSpawnMovementData_NoteJumpValueType::BeatOffset
    ) {
        let ratio = (target / initial).min(1.0);
        this._halfJumpDuration = this._initOneBeatDuration * this._halfJumpDurationInBeats / ratio;
        this._jumpDuration = this._halfJumpDuration * 2.0;
    }
    this._waitingDuration = this._spawnAheadTime - 0.5 - this._halfJumpDuration;
    this._jumpDistance = target * this._jumpDuration;
    this._halfJumpDistance = this._jumpDistance * 0.5;

    let (center, forward) = (&this._centerPosition, &this._forwardVector);
    let along = |distance: f32| Vector3 {
        x: center.x + forward.x * distance,
        y: center.y + forward.y * distance,
        z: center.z + forward.z * distance,
    };
    let half = this._halfJumpDistance;
    let (start, end, jump_end) = (along(100.0 + half), along(half), along(-half));
    this._moveStartPosition = start;
    this._moveEndPosition = end;
    this._jumpEndPosition = jump_end;
}

// Note spawn lines. quest-hook cannot mark a hook final, so this one
// goes to flamingo directly. Final makes it run after other mods' hooks.

/// Trampoline to the original method.
static NOTE_WAS_SPAWNED: AtomicPtr<c_void> = AtomicPtr::new(std::ptr::null_mut());

type NoteWasSpawned = extern "C" fn(*mut c_void, *mut c_void);

extern "C" fn note_was_spawned(this: *mut c_void, note: *mut c_void) {
    let (mut custom, mut show) = (false, false);
    // SAFETY: both out-pointers are valid for the call.
    unsafe { sc_note_spawn_lines(&mut custom, &mut show) };
    if custom && !show {
        return;
    }
    let original = NOTE_WAS_SPAWNED.load(Ordering::Acquire);
    if !original.is_null() {
        // SAFETY: the trampoline has the hooked method's signature.
        let original = unsafe { std::mem::transmute::<*mut c_void, NoteWasSpawned>(original) };
        original(this, note);
    }
}

fn install_note_was_spawned() {
    let method = Il2CppClass::find("", "BeatLineManager").and_then(|class| {
        class
            .find_method_callee::<&mut Il2CppObject, (AnyObject,), ()>("HandleNoteWasSpawned")
            .ok()
    });
    let Some(target) = method.and_then(|method| method.raw().methodPointer) else {
        log_error("Failed to find BeatLineManager.HandleNoteWasSpawned");
        return;
    };
    let Ok(name) = HookName::namespaced("songcore", "note_was_spawned") else {
        return;
    };
    // SAFETY: the signature was checked against the method above.
    let installed = unsafe {
        HookBuilder::new().name(name).final_hook(true).install(
            target as *mut Instruction,
            note_was_spawned as NoteWasSpawned as *mut c_void,
        )
    };
    match installed {
        Ok(hook) => {
            if let Some(original) = hook.original() {
                NOTE_WAS_SPAWNED.store(original.cast_mut().cast(), Ordering::Release);
            }
            // Dropping the handle would uninstall the hook.
            std::mem::forget(hook);
            log_info("Installed Rust hook note_was_spawned");
        }
        Err(error) => log_error(&format!(
            "Failed to install Rust hook note_was_spawned: {error}"
        )),
    }
}
