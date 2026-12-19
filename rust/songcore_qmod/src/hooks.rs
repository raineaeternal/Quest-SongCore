//! The self-contained hooks. The rest are in `cpp/src/Hooks`.
//!
//! Every parameter and result uses its `bs_cordl` type, even when it is only
//! forwarded, so quest-hook's install-time check compares the whole signature
//! against the game's. SongCore's own classes are the exception: `bs_cordl`
//! has none, so those are looked up by name.
// Parameter counts come from the game's methods.
#![allow(clippy::too_many_arguments)]

use std::ffi::c_void;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};

use bs_cordl::Analytics::Model::TelemetryModel;
use bs_cordl::BeatGames::Analytics::AnalyticsEventsDispatcher;
use bs_cordl::BeatGames::Analytics::Events::TelemetryEventSender;
use bs_cordl::BeatmapSaveDataVersion2_6_0AndEarlier::{BeatmapSaveData, EventData};
use bs_cordl::GlobalNamespace::{
    AnnotatedBeatmapLevelCollectionCell, BeatLineManager, BeatmapKey, BeatmapLevel,
    BeatmapLevelPack, BeatmapObjectSpawnMovementData_NoteJumpValueType, EnvironmentInfoSO,
    GameplayModifiers, IEntitlementModel, IReadonlyBeatmapData, LevelBar, NoteController,
    PlayerSpecificSettings, SaberManager, SaberManager_InitData, SaberType,
    VariableMovementDataProvider,
};
use bs_cordl::UnityEngine::{Mathf, Vector3};
use flamingo_rs::{HookBuilder, HookName, Instruction};
use log::{error, info};
use quest_hook::hook;
use quest_hook::libil2cpp::{
    Gc, Il2CppArray, Il2CppClass, Il2CppObject, Il2CppString, Type, WrapRaw, write_barrier,
};

use crate::overrides;

macro_rules! install {
    ($($hook:ident),* $(,)?) => {$(
        // SAFETY: called once, from the mod's load, before the game runs the
        // hooked methods.
        match $hook.install() {
            Ok(_) => info!("Installed Rust hook {}", stringify!($hook)),
            Err(error) => error!(
                "Failed to install Rust hook {}: {error}",
                stringify!($hook)
            ),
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
// parameter named `this` as the receiver, hence the `allow`s.

#[hook(
    "BeatGames.Analytics.Events",
    "TelemetryEventSender",
    "SendTelemetryEvent"
)]
#[allow(unused_variables)]
fn send_telemetry_event(
    this: &mut TelemetryEventSender,
    _event_name: Gc<Il2CppString>,
    _event_family: Gc<Il2CppString>,
    _string_value: Gc<Il2CppString>,
    _int_value: i32,
    _duration_ms: i32,
    _tags: Gc<Il2CppArray<Gc<Il2CppString>>>,
) {
}

#[hook("Analytics.Model", "TelemetryModel", "SendAppLoadingEvent")]
#[allow(unused_variables)]
fn send_app_loading_event(
    this: &mut TelemetryModel,
    _event_name: Gc<Il2CppString>,
    _duration_ms: i32,
) {
}

#[hook("Analytics.Model", "TelemetryModel", "SendLevelLoadingEvent")]
#[allow(unused_variables)]
fn send_level_loading_event(
    this: &mut TelemetryModel,
    _event_name: Gc<Il2CppString>,
    _level_key: Gc<Il2CppString>,
    _duration_ms: i32,
    _int_value: i32,
) {
}

#[hook("Analytics.Model", "TelemetryModel", "SetEventDispatcher")]
#[allow(unused_variables)]
fn set_event_dispatcher(this: &mut TelemetryModel, _dispatcher: Gc<AnalyticsEventsDispatcher>) {}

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

/// SetupData releases earlier covers; OnDestroy must release the final request.
#[hook("", "LevelBar", "OnDestroy")]
fn level_bar_on_destroy(this: &mut LevelBar) {
    level_bar_on_destroy.original(this);

    let level = std::mem::replace(&mut this._beatmapLevel, Gc::null());
    let Some(level) = level.as_ref() else {
        return;
    };
    let mut media = level.previewMediaData;
    unload_cover_sprite(&mut media);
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
        error!("Failed to find UnloadCoverSprite");
        return;
    };
    // SAFETY: it takes no arguments and returns void.
    if let Err(error) = unsafe { implementation.invoke_unchecked::<_, _, (), 0>(media, ()) } {
        error!("UnloadCoverSprite threw: {error:?}");
    }
}

/// Whether `pack` is a `SongCore::SongLoader::CustomLevelPack`.
fn is_custom_level_pack(pack: Gc<BeatmapLevelPack>) -> bool {
    let Some(pack) = pack.as_ref() else {
        return false;
    };
    // custom-types registers its classes under the stringified C++ namespace.
    Il2CppClass::find("SongCore::SongLoader", "CustomLevelPack")
        .is_some_and(|level_pack| level_pack.is_assignable_from(pack.class()))
}

/// Hides the download icon on SongCore's packs.
#[hook("", "AnnotatedBeatmapLevelCollectionCell", "RefreshAvailabilityAsync")]
fn refresh_availability(
    this: &mut AnnotatedBeatmapLevelCollectionCell,
    entitlement_model: Gc<IEntitlementModel>,
) {
    refresh_availability.original(this, entitlement_model);

    if is_custom_level_pack(this._beatmapLevelPack)
        && let Err(error) = this.SetDownloadIconVisible(false)
    {
        error!("SetDownloadIconVisible failed: {error:?}");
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
    if let Some(one_saber) = overrides::one_saber()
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
            Err(error) => error!("SaberManager.InitData failed: {error:?}"),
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
//
// This hook skips the original when a map hides its rotation spawn lines,
// and an early return cuts off everything closer to the original than the
// hook that returns. As a final hook, the closest to it, this one's early
// return can therefore only ever skip the game's own method, never another
// mod's hook on it. flamingo calls this placement `final`, and exposes it
// as `HookBuilder::final_hook`. quest-hook has no equivalent: its `before`
// and `after` order a hook against named ones already installed, not
// against every hook, including ones installed later.

/// What flamingo calls: `BeatLineManager.HandleNoteWasSpawned`. A `Gc` is
/// a plain pointer, so this has the machine signature the game calls with.
/// The original is unsafe to call, as quest-hook treats every original.
type HandleNoteWasSpawned =
    unsafe extern "C" fn(this: Gc<BeatLineManager>, note: Gc<NoteController>);

/// Trampoline to the original method, set once at install.
static ORIGINAL: OnceLock<HandleNoteWasSpawned> = OnceLock::new();

extern "C" fn note_was_spawned(this: Gc<BeatLineManager>, note: Gc<NoteController>) {
    let (custom, show) = overrides::note_spawn_lines();
    if custom && !show {
        return;
    }
    if let Some(original) = ORIGINAL.get() {
        // SAFETY: the trampoline has the hooked method's signature, and the
        // game would have run the original itself had we not hooked it.
        unsafe { original(this, note) };
    }
}

/// Installs the hook, and sets `ORIGINAL` to the trampoline.
/// We do this since quest-hook cannot mark a hook final, so we use flamingo directly.
/// TODO: Consider adding a `final_hook` option to quest-hook's `HookBuilder`.
fn install_note_was_spawned() {
    // TODO: `Type::class()` panics if the class is ever missing, while the
    // #[hook] installs only log. Decide later whether this one should too.
    let Some(target) = BeatLineManager::class()
        .find_method_callee::<&mut BeatLineManager, (Gc<NoteController>,), ()>(
            "HandleNoteWasSpawned",
        )
        .ok()
        .and_then(|method| method.raw().methodPointer)
    else {
        error!("Failed to find BeatLineManager.HandleNoteWasSpawned");
        return;
    };
    let Ok(name) = HookName::namespaced("songcore", "note_was_spawned") else {
        return;
    };
    let hook = note_was_spawned as HandleNoteWasSpawned;
    // SAFETY: the signature was checked against the method above.
    let installed = unsafe {
        HookBuilder::new()
            .name(name)
            .final_hook(true)
            .install(target as *mut Instruction, hook as *mut c_void)
    };
    match installed {
        Ok(installed) => {
            if let Some(original) = installed.original() {
                // SAFETY: the trampoline has the hooked method's signature.
                let original: HandleNoteWasSpawned = unsafe { std::mem::transmute(original) };
                let _ = ORIGINAL.set(original);
            }
            // Dropping the handle would uninstall the hook.
            std::mem::forget(installed);
            info!("Installed Rust hook note_was_spawned");
        }
        Err(error) => error!("Failed to install Rust hook note_was_spawned: {error}"),
    }
}
