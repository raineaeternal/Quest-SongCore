//! `ClampPatchesHooks.cpp`: notes and sliders on lines and layers past the
//! game's own.

use std::sync::OnceLock;

use bs_cordl::GlobalNamespace::{
    BeatmapDataItem, BeatmapObjectsInTimeRowProcessor, BeatmapObjectsInTimeRowProcessor_SliderTailData,
    BeatmapObjectsInTimeRowProcessor_TimeSliceContainer_1, NoteData, SliderData,
};
use bs_cordl::System::Collections::Generic::List_1;
use log::error;
use quest_hook::hook;
use quest_hook::libil2cpp::Gc;
use songcore_core::types::NoteLineLayer;
use songcore_core::util;
use songcore_il2cpp::Object;

pub fn install() {
    install!(handle_all_notes_and_sliders_did_finish_time_slice,);
}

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

fn nested_class(outer: &str, name: &str) -> songcore_il2cpp::Class {
    quest_hook::libil2cpp::Il2CppClass::find("", outer)
        .and_then(|class| class.nested_types().iter().find(|nested| nested.name() == name).copied())
        .map(|class| songcore_il2cpp::Class(std::ptr::from_ref(class).cast_mut().cast()))
        .unwrap_or(songcore_il2cpp::Class::NULL)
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

fn list_items<T>(list: Gc<List_1<T>>) -> Vec<T>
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
