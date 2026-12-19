//! `ClampPatchesHooks.cpp`, `NegativeNJSOverrideHooks.cpp`,
//! `GameCoreInstallerHooks.cpp`, `OneSaberHooks.cpp` and the colour half of
//! `OverrideColorsAndRotationEventsHooks.cpp`.

use std::sync::OnceLock;

use bs_cordl::GlobalNamespace::{
    BeatmapDataItem, BeatmapObjectsInTimeRowProcessor, BeatmapObjectsInTimeRowProcessor_SliderTailData,
    BeatmapObjectsInTimeRowProcessor_TimeSliceContainer_1, ColorScheme, GameplayCoreInstaller, NoteData,
    SaberManager, SaberManager_InitData, SliderData, VariableMovementDataProvider,
};
use bs_cordl::System::Collections::Generic::List_1;
use bs_cordl::UnityEngine::{Color, Mathf, Vector3};
use log::error;
use quest_hook::hook;
use quest_hook::libil2cpp::{ByRef, Gc, Il2CppObject};
use songcore_core::songs;
use songcore_core::state::config;
use songcore_core::types::{BeatmapKey, NoteLineLayer};
use songcore_core::util::{self, Any};
use songcore_il2cpp::{Object, zenject};

use crate::overrides;

pub fn install() {
    install!(
        handle_all_notes_and_sliders_did_finish_time_slice,
        manual_update,
        install_bindings,
        saber_manager_start,
        gameplay_core_scene_setup_data_ctor,
    );
}

const MIN_NOTE_JUMP_MOVEMENT_SPEED: f32 = VariableMovementDataProvider::kMinNoteJumpMovementSpeed;

fn is<T>(object: Gc<T>, name: &std::ffi::CStr) -> bool {
    let class = songcore_il2cpp::class(c"", name);
    unsafe { songcore_il2cpp::ffi::sc_is_instance(Object(object.get_pointer().cast_mut().cast()), class) }
}

fn note(item: Gc<BeatmapDataItem>) -> Option<Gc<NoteData>> {
    is(item, c"NoteData").then(|| util::cast(item))
}

fn slider(item: Gc<BeatmapDataItem>) -> Option<Gc<SliderData>> {
    is(item, c"SliderData").then(|| util::cast(item))
}

fn slider_tail(item: Gc<BeatmapDataItem>) -> Option<Gc<SliderData>> {
    static CLASS: OnceLock<usize> = OnceLock::new();
    let class = *CLASS.get_or_init(|| nested_class("BeatmapObjectsInTimeRowProcessor", "SliderTailData").0 as usize);
    let is_tail = unsafe {
        songcore_il2cpp::ffi::sc_is_instance(
            Object(item.get_pointer().cast_mut().cast()),
            songcore_il2cpp::Class(class as *mut _),
        )
    };
    if !is_tail {
        return None;
    }
    util::cast::<_, BeatmapObjectsInTimeRowProcessor_SliderTailData>(item)
        .as_ref()
        .map(|tail| tail.slider)
}

/// A `NoteLineLayer` field as its integer, which custom maps take past the
/// declared values.
fn layer(field: &bs_cordl::GlobalNamespace::NoteLineLayer) -> i32 {
    // SAFETY: the enum is an `int` in memory.
    unsafe { *std::ptr::from_ref(field).cast::<i32>() }
}

fn note_layer(note: Gc<NoteData>) -> i32 {
    note.as_ref().map_or(0, |note| layer(&note._noteLineLayer_k__BackingField))
}

fn before_jump_note_layer(note: Gc<NoteData>) -> NoteLineLayer {
    NoteLineLayer(note.as_ref().map_or(0, |note| layer(&note._beforeJumpNoteLineLayer_k__BackingField)))
}

/// For the setters that take a `NoteLineLayer`: custom maps pass values past
/// the declared ones, which the bs_cordl enum cannot hold.
fn set_line_layer<T>(target: Gc<T>, name: &str, layer: NoteLineLayer) {
    let _: Option<()> = util::call_on(target, name, (layer,));
}

fn log_error<T>(name: &str, result: quest_hook::libil2cpp::Result<T>) {
    if let Err(error) = result {
        error!("{name} threw: {error:?}");
    }
}

fn set_has_head_note(mut slider: Gc<SliderData>) {
    if let Some(slider) = slider.as_mut() {
        log_error("SliderData.SetHasHeadNote", slider.SetHasHeadNote(true));
    }
}

pub(crate) fn list_items<T>(list: Gc<List_1<T>>) -> Vec<T>
where
    for<'a> T: quest_hook::libil2cpp::Type<Held<'a> = T> + Copy,
{
    list.as_ref()
        .map(|list| {
            let mut items = util::elements(list._items);
            items.truncate(usize::try_from(list._size).unwrap_or(0));
            items
        })
        .unwrap_or_default()
}

// The game indexes a list per column with the note's line index. Custom maps
// use line indices outside 0 to 3, so this copy of the method clamps it.
#[hook("", "BeatmapObjectsInTimeRowProcessor", "HandleCurrentTimeSliceAllNotesAndSlidersDidFinishTimeSlice")]
fn handle_all_notes_and_sliders_did_finish_time_slice(
    this: &mut BeatmapObjectsInTimeRowProcessor,
    all_objects_time_slice: Gc<BeatmapObjectsInTimeRowProcessor_TimeSliceContainer_1<Gc<BeatmapDataItem>>>,
    _next_time_slice_time: f32,
) {
    let columns: Vec<Gc<List_1<Gc<NoteData>>>> = util::elements(this._notesInColumnsReusableProcessingListOfLists);
    for mut column in columns.iter().copied() {
        if let Some(column) = column.as_mut() {
            let _ = column.Clear();
        }
    }
    let items = all_objects_time_slice
        .as_ref()
        .map(|slice| list_items(slice._items))
        .unwrap_or_default();

    for &item in &items {
        let Some(note) = note(item) else { continue };
        let line_index = note.as_ref().map_or(0, |note| note._lineIndex_k__BackingField);
        let Some(mut column) = columns.get(line_index.clamp(0, 3) as usize).copied() else {
            continue;
        };
        // After the next highest line layer.
        let mut added = false;
        for (j, existing) in list_items(column).into_iter().enumerate() {
            // A game bug divides by zero and leaves null notes; skip them.
            if existing.is_null() {
                continue;
            }
            if note_layer(existing) > note_layer(note) {
                if let Some(column) = column.as_mut() {
                    let _ = column.Insert(j as i32, note);
                }
                added = true;
                break;
            }
        }
        if !added && let Some(column) = column.as_mut() {
            let _ = column.Add(note);
        }
    }
    for &column in &columns {
        let mut line_layer = 0;
        for note in list_items(column) {
            if !note.is_null() {
                set_line_layer(note, "SetBeforeJumpNoteLineLayer", NoteLineLayer(line_layer));
                line_layer += 1;
            }
        }
    }

    for &item in &items {
        let Some(slider) = slider(item) else { continue };
        for &other in &items {
            let Some(mut note) = note(other) else { continue };
            if BeatmapObjectsInTimeRowProcessor::SliderHeadPositionOverlapsWithNote(slider, note).unwrap_or(false) {
                set_has_head_note(slider);
                set_line_layer(slider, "SetHeadBeforeJumpLineLayer", before_jump_note_layer(note));
                let burst = slider.as_ref().is_some_and(|slider| {
                    // SAFETY: `SliderData.Type` is an `int` in memory.
                    unsafe { *std::ptr::from_ref(&slider._sliderType_k__BackingField).cast::<i32>() == 1 }
                });
                if let Some(note) = note.as_mut() {
                    if burst {
                        log_error("NoteData.ChangeToBurstSliderHead", note.ChangeToBurstSliderHead());
                    } else {
                        log_error("NoteData.MarkAsSliderHead", note.MarkAsSliderHead());
                    }
                }
            }
        }
    }

    let tail_layer = |slider: Gc<SliderData>| {
        NoteLineLayer(slider.as_ref().map_or(0, |slider| layer(&slider._tailBeforeJumpLineLayer_k__BackingField)))
    };
    for &item in &items {
        let Some(first) = slider(item) else { continue };
        for &other in &items {
            let Some(second) = slider(other) else { continue };
            if first.get_pointer() == second.get_pointer() {
                continue;
            }
            if BeatmapObjectsInTimeRowProcessor::SliderHeadPositionOverlapsWithBurstTail(first, second).unwrap_or(false) {
                set_has_head_note(first);
                set_line_layer(first, "SetHeadBeforeJumpLineLayer", tail_layer(second));
            }
        }
        for &other in &items {
            let Some(tail) = slider_tail(other) else { continue };
            if BeatmapObjectsInTimeRowProcessor::SliderHeadPositionOverlapsWithBurstTail(first, tail).unwrap_or(false) {
                set_has_head_note(first);
                set_line_layer(first, "SetHeadBeforeJumpLineLayer", tail_layer(tail));
            }
        }
    }

    for &item in &items {
        let Some(mut slider) = slider_tail(item) else { continue };
        for &other in &items {
            let Some(mut note) = note(other) else { continue };
            if BeatmapObjectsInTimeRowProcessor::SliderTailPositionOverlapsWithNote(slider, note).unwrap_or(false) {
                if let Some(slider) = slider.as_mut() {
                    log_error("SliderData.SetHasTailNote", slider.SetHasTailNote(true));
                }
                set_line_layer(slider, "SetTailBeforeJumpLineLayer", before_jump_note_layer(note));
                if let Some(note) = note.as_mut() {
                    log_error("NoteData.MarkAsSliderTail", note.MarkAsSliderTail());
                }
            }
        }
    }
}

fn add(a: &Vector3, b: &Vector3) -> Vector3 {
    Vector3 { x: a.x + b.x, y: a.y + b.y, z: a.z + b.z }
}

fn sub(a: &Vector3, b: &Vector3) -> Vector3 {
    Vector3 { x: a.x - b.x, y: a.y - b.y, z: a.z - b.z }
}

fn scale(a: &Vector3, d: f32) -> Vector3 {
    Vector3 { x: a.x * d, y: a.y * d, z: a.z * d }
}

// PC SongCore's AllowNegativeNoteJumpSpeedPatch, as a copy of the method:
// the target speed keeps the initial speed's sign.
#[hook("", "VariableMovementDataProvider", "ManualUpdate")]
fn manual_update(this: &mut VariableMovementDataProvider, song_time: f32) {
    let relative = this._relativeNoteJumpSpeedInterpolation.GetValue(song_time).unwrap_or(0.0);
    let note_jump_speed = this._initNoteJumpMovementSpeed + relative;
    let positive = note_jump_speed.max(MIN_NOTE_JUMP_MOVEMENT_SPEED);
    let negative = note_jump_speed.min(-MIN_NOTE_JUMP_MOVEMENT_SPEED);
    this._targetNoteJumpMovementSpeed = if this._initNoteJumpMovementSpeed > 0.0 { positive } else { negative };

    this._wasUpdatedThisFrame_k__BackingField = false;
    if Mathf::Approximately(this._prevNoteJumpMovementSpeed, this._targetNoteJumpMovementSpeed).unwrap_or(false) {
        return;
    }
    this._wasUpdatedThisFrame_k__BackingField = true;
    this._prevNoteJumpMovementSpeed = this._noteJumpMovementSpeed;
    this._noteJumpMovementSpeed = this._targetNoteJumpMovementSpeed;
    // SAFETY: `NoteJumpValueType` is an `int` in memory.
    let value_type = unsafe { *std::ptr::from_ref(&this._noteJumpValueType).cast::<i32>() };
    const BEAT_OFFSET: i32 = 1;
    if value_type == BEAT_OFFSET {
        let ratio = (this._noteJumpMovementSpeed / this._initNoteJumpMovementSpeed).min(1.0);
        this._halfJumpDuration = this._initOneBeatDuration * this._halfJumpDurationInBeats / ratio;
        this._jumpDuration = this._halfJumpDuration * 2.0;
    }
    this._waitingDuration = this._spawnAheadTime - 0.5 - this._halfJumpDuration;
    this._jumpDistance = this._noteJumpMovementSpeed * this._jumpDuration;
    this._halfJumpDistance = this._jumpDistance * 0.5;
    this._moveStartPosition =
        add(&this._centerPosition, &scale(&this._forwardVector, 100.0 + this._halfJumpDistance));
    this._moveEndPosition = add(&this._centerPosition, &scale(&this._forwardVector, this._halfJumpDistance));
    this._jumpEndPosition = sub(&this._centerPosition, &scale(&this._forwardVector, this._halfJumpDistance));
}

/// The setup data's level, key and difficulty data.
fn setup_data(installer: &GameplayCoreInstaller) -> Option<(Gc<Any>, Gc<Any>, BeatmapKey)> {
    let setup: Gc<Any> = util::cast(installer._sceneSetupData);
    let level: Gc<Any> = util::call_on(setup, "get_beatmapLevel", ())?;
    let key: BeatmapKey = util::call_on(setup, "get_beatmapKey", ())?;
    Some((setup, level, key))
}

/// The map's negative note jump speed reaches the spawn controller.
fn negative_njs_patch(container: Gc<Any>, level: Gc<Any>, key: &BeatmapKey) {
    let data: Option<Gc<bs_cordl::GlobalNamespace::BeatmapBasicData>> = util::call_on(
        level,
        "GetDifficultyBeatmapData",
        (key.gameplay_type, key.characteristic, key.difficulty),
    );
    let Some(speed) = data.and_then(|data| data.as_ref().map(|data| data.noteJumpMovementSpeed)) else {
        return;
    };
    let init_data_class = nested_class("BeatmapObjectSpawnController", "InitData");
    let init_data = zenject::try_resolve(unity_object(container), init_data_class);
    let mut init_data: Gc<bs_cordl::GlobalNamespace::BeatmapObjectSpawnController_InitData> =
        Gc::new(init_data.0.cast());
    if speed <= -MIN_NOTE_JUMP_MOVEMENT_SPEED
        && let Some(init_data) = init_data.as_mut()
    {
        init_data.noteJumpMovementSpeed = speed;
    }
}

fn unity_object(object: Gc<Any>) -> Object {
    Object(object.get_pointer().cast_mut().cast())
}

fn nested_class(outer: &str, name: &str) -> songcore_il2cpp::Class {
    quest_hook::libil2cpp::Il2CppClass::find("", outer)
        .and_then(|class| class.nested_types().iter().find(|nested| nested.name() == name).copied())
        .map(|class| songcore_il2cpp::Class(std::ptr::from_ref(class).cast_mut().cast()))
        .unwrap_or(songcore_il2cpp::Class::NULL)
}

// Postfix. The one saber override that once lived here is a GameCore service
// and the `SaberManager.Start` hook, because the characteristic's colour
// count is computed now.
#[hook("", "GameplayCoreInstaller", "InstallBindings")]
fn install_bindings(this: &mut GameplayCoreInstaller) {
    install_bindings.original(this);
    let Some((_, level, key)) = setup_data(this) else {
        return;
    };
    let container: Gc<Any> = match this.get_Container() {
        Ok(container) => util::cast(container),
        Err(error) => {
            error!("MonoInstallerBase.get_Container threw: {error:?}");
            Gc::null()
        }
    };
    negative_njs_patch(container, level, &key);
    // PC SongCore's BindBeatmapLevelHook.
    zenject::bind_instance(
        unity_object(container),
        songcore_il2cpp::class(c"", c"BeatmapLevel"),
        unity_object(level),
    );
}

#[hook("", "SaberManager", "Start")]
fn saber_manager_start(this: &mut SaberManager) {
    if let Some(one_saber) = overrides::one_saber()
        && let Some(init_data) = this._initData.as_ref()
    {
        let one_saber_type = util::copy(&init_data.oneSaberType);
        match SaberManager_InitData::New(one_saber, one_saber_type) {
            Ok(replaced) => util::store(&mut this._initData, replaced),
            Err(error) => error!("SaberManager.InitData failed: {error:?}"),
        }
    }
    saber_manager_start.original(this);
}

fn color(color: song_load_rs::details::Color) -> Color {
    Color { r: color.r, g: color.g, b: color.b, a: color.a }
}

fn get_color(
    mut scheme: Gc<ColorScheme>,
    getter: fn(&mut ColorScheme) -> quest_hook::libil2cpp::Result<Color>,
) -> Color {
    let black = Color { r: 0.0, g: 0.0, b: 0.0, a: 0.0 };
    let Some(scheme) = scheme.as_mut() else {
        return black;
    };
    getter(scheme).unwrap_or_else(|error| {
        error!("ColorScheme getter threw: {error:?}");
        black
    })
}

fn is_default(color: &Color) -> bool {
    color.r == 0.0 && color.g == 0.0 && color.b == 0.0 && color.a == 0.0
}

/// The base scheme with the map's colours merged in, or null when all colour
/// overrides are off or the map has none.
fn override_color_scheme(base: Gc<ColorScheme>, level: Gc<Any>, key: &BeatmapKey) -> Gc<ColorScheme> {
    let config = config();
    if !config.custom_song_obstacle_colors && !config.custom_song_environment_colors && !config.custom_song_note_colors {
        return Gc::null();
    }
    let Some(custom_level) = songs::level_by_object(util::cast(level)) else {
        return Gc::null();
    };
    let Some(colors) = custom_level.difficulty_details(key).and_then(|details| details.custom_colors.clone()) else {
        return Gc::null();
    };

    let mut saber_a = get_color(base, ColorScheme::get_saberAColor);
    let mut saber_b = get_color(base, ColorScheme::get_saberBColor);
    let mut environment_0 = get_color(base, ColorScheme::get_environmentColor0);
    let mut environment_1 = get_color(base, ColorScheme::get_environmentColor1);
    let mut environment_w = get_color(base, ColorScheme::get_environmentColorW);
    let mut environment_0_boost = get_color(base, ColorScheme::get_environmentColor0Boost);
    let mut environment_1_boost = get_color(base, ColorScheme::get_environmentColor1Boost);
    let mut environment_w_boost = get_color(base, ColorScheme::get_environmentColorWBoost);
    let mut obstacles = get_color(base, ColorScheme::get_obstaclesColor);

    let set = |target: &mut Color, value: Option<song_load_rs::details::Color>| {
        if let Some(value) = value {
            *target = color(value);
        }
    };
    if config.custom_song_obstacle_colors {
        set(&mut obstacles, colors.obstacle_color);
    }
    if config.custom_song_note_colors {
        set(&mut saber_a, colors.color_left);
        set(&mut saber_b, colors.color_right);
    }
    // Environment colours fall back to the map's note colours before the base.
    set(&mut environment_0, colors.color_left);
    set(&mut environment_1, colors.color_right);
    if config.custom_song_environment_colors {
        set(&mut environment_0, colors.env_color_left);
        set(&mut environment_1, colors.env_color_right);
        set(&mut environment_w, colors.env_color_white);
        set(&mut environment_0_boost, colors.env_color_left_boost);
        set(&mut environment_1_boost, colors.env_color_right_boost);
        set(&mut environment_w_boost, colors.env_color_white_boost);
    }
    let use_override_boost_colors = !is_default(&environment_0_boost) && !is_default(&environment_1_boost);
    let name = || util::string("SongCoreOverrideColorScheme");
    ColorScheme::New_Il2CppString_Il2CppString__cordl_bool_Il2CppString__cordl_bool__cordl_bool_Color_Color__cordl_bool_Color_Color_Color__cordl_bool_Color_Color_Color_Color1(
        name(),
        name(),
        true,
        name(),
        false,
        true,
        saber_a,
        saber_b,
        true,
        environment_0,
        environment_1,
        environment_w,
        use_override_boost_colors,
        environment_0_boost,
        environment_1_boost,
        environment_w_boost,
        obstacles,
    )
    .unwrap_or_default()
}

// The colour scheme is swapped as it goes into the gameplay setup data, as PC
// SongCore does with set_colorScheme during Init.
#[hook("", "GameplayCoreSceneSetupData", ".ctor")]
fn gameplay_core_scene_setup_data_ctor(
    this: &mut Il2CppObject,
    beatmap_key: ByRef<BeatmapKey>,
    beatmap_level: Gc<Any>,
    gameplay_modifiers: Gc<Il2CppObject>,
    player_specific_settings: Gc<Il2CppObject>,
    practice_settings: Gc<Il2CppObject>,
    target_environment_info: Gc<Il2CppObject>,
    original_environment_info: Gc<Il2CppObject>,
    color_scheme: Gc<ColorScheme>,
    settings_manager: Gc<Il2CppObject>,
    audio_clip_async_loader: Gc<Il2CppObject>,
    beatmap_data_loader: Gc<Il2CppObject>,
    beatmap_levels_entitlement_model: Gc<Il2CppObject>,
    enable_beatmap_data_caching: bool,
    environments_list_model: Gc<Il2CppObject>,
    allow_null_beatmap_level_data: bool,
    beatmap_levels_model: Gc<Il2CppObject>,
    beatmap_level_data: Gc<Il2CppObject>,
) {
    let mut color_scheme = color_scheme;
    let override_scheme = override_color_scheme(color_scheme, beatmap_level, &beatmap_key);
    if !override_scheme.is_null() {
        color_scheme = override_scheme;
    }
    gameplay_core_scene_setup_data_ctor.original(
        this,
        beatmap_key,
        beatmap_level,
        gameplay_modifiers,
        player_specific_settings,
        practice_settings,
        target_environment_info,
        original_environment_info,
        color_scheme,
        settings_manager,
        audio_clip_async_loader,
        beatmap_data_loader,
        beatmap_levels_entitlement_model,
        enable_beatmap_data_caching,
        environments_list_model,
        allow_null_beatmap_level_data,
        beatmap_levels_model,
        beatmap_level_data,
    )
}
