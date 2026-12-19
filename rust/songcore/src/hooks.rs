//! Ports of the self-contained hooks in `src/Hooks` on `main`.
//!
//! `bs_cordl` types appear only where a hook reads something. Arguments that
//! are only forwarded and are classes, strings or arrays are `Il2CppObject`,
//! which quest-hook's signature check accepts for them.
// Parameter counts come from the game's methods.
#![allow(clippy::too_many_arguments)]

use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, AtomicPtr, Ordering};

use bs_cordl::BeatmapSaveDataVersion2_6_0AndEarlier::{BeatmapSaveData, EventData};
use bs_cordl::GlobalNamespace::{BeatmapKey, BeatmapLevel, IReadonlyBeatmapData, LevelBar};
use flamingo_rs::{HookBuilder, HookName, Instruction};
use quest_hook::hook;
use quest_hook::libil2cpp::{Gc, Il2CppClass, Il2CppObject, Il2CppString, WrapRaw};
use songcore_il2cpp::{log_error, log_info};

type AnyObject = Gc<Il2CppObject>;

macro_rules! install {
    ($($hook:ident),* $(,)?) => {$(
        // SAFETY: called once, from the mod's load, before the game runs the
        // hooked methods.
        match $hook.install() {
            Ok(_) => songcore_il2cpp::log_info(concat!("Installed Rust hook ", stringify!($hook))),
            Err(error) => songcore_il2cpp::log_error(&format!(
                "Failed to install Rust hook {}: {error}",
                stringify!($hook)
            )),
        }
    )*};
}

mod characteristics;
pub mod gameplay;
mod loading;
mod ui;

pub fn install() {
    characteristics::install();
    gameplay::install();
    loading::install();
    ui::install();
    install!(
        send_telemetry_event,
        send_app_loading_event,
        send_level_loading_event,
        set_event_dispatcher,
        create_transformed_beatmap_data,
        create_merged_obstacles,
        level_bar_on_destroy,
        convert_pre_v2_5,
    );
    install_note_was_spawned();
}

// TelemetryHooks.cpp: every replacement does nothing. `#[hook]` only treats a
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
    let custom = is_custom_level(level);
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

// NoteSpawnLinesHooks.cpp. quest-hook cannot mark a hook final, so this one
// goes to flamingo directly. Final makes it run after other mods' hooks.

/// Set by the GameCore rotation spawn lines override.
pub static NOTE_SPAWN_LEVEL_IS_CUSTOM: AtomicBool = AtomicBool::new(false);
pub static SHOW_ROTATION_SPAWN_LINES: AtomicBool = AtomicBool::new(true);

/// Trampoline to the original method.
static NOTE_WAS_SPAWNED: AtomicPtr<c_void> = AtomicPtr::new(std::ptr::null_mut());

type NoteWasSpawned = extern "C" fn(*mut c_void, *mut c_void);

extern "C" fn note_was_spawned(this: *mut c_void, note: *mut c_void) {
    if NOTE_SPAWN_LEVEL_IS_CUSTOM.load(Ordering::Relaxed)
        && !SHOW_ROTATION_SPAWN_LINES.load(Ordering::Relaxed)
    {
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
    raw_hook(
        "note_was_spawned",
        method,
        note_was_spawned as NoteWasSpawned as *mut c_void,
        &NOTE_WAS_SPAWNED,
        true,
    );
}

/// Hooks `method` through flamingo directly, for methods `#[hook]` cannot
/// name or hooks that must be final. `original` receives the trampoline.
pub(crate) fn raw_hook(
    name: &str,
    method: Option<&'static quest_hook::libil2cpp::MethodInfo>,
    replacement: *mut c_void,
    original: &AtomicPtr<c_void>,
    final_hook: bool,
) {
    let Some(target) = method.and_then(|method| method.raw().methodPointer) else {
        log_error(&format!("Failed to find the method for Rust hook {name}"));
        return;
    };
    let Ok(hook_name) = HookName::namespaced("songcore", name) else {
        return;
    };
    // SAFETY: callers pass a replacement with the method's signature.
    let installed = unsafe {
        HookBuilder::new()
            .name(hook_name)
            .final_hook(final_hook)
            .install(target as *mut Instruction, replacement)
    };
    match installed {
        Ok(hook) => {
            if let Some(trampoline) = hook.original() {
                original.store(trampoline.cast_mut().cast(), Ordering::Release);
            }
            // Dropping the handle would uninstall the hook.
            std::mem::forget(hook);
            log_info(&format!("Installed Rust hook {name}"));
        }
        Err(error) => log_error(&format!("Failed to install Rust hook {name}: {error}")),
    }
}

