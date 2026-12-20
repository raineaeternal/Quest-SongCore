//! `ClampPatchesHooks.cpp`: a copy of the game's time slice processing that
//! clamps the line index. Custom maps use line indices outside 0 to 3, which
//! the game uses straight into a list of columns. `movement.rs` holds the
//! other clamp patch.
//!
//! The game's own layer fields are read and written as plain integers, as
//! custom maps take `NoteLineLayer` past its declared values and the game's
//! divide-by-zero bug leaves nulls in the lists.

use bs_cordl::GlobalNamespace::{
    BeatmapDataItem, BeatmapObjectsInTimeRowProcessor,
    BeatmapObjectsInTimeRowProcessor_SliderTailData,
    BeatmapObjectsInTimeRowProcessor_TimeSliceContainer_1, NoteData, SliderData,
};
use bs_cordl::System::Collections::Generic::List_1;
use quest_hook::hook;
use quest_hook::libil2cpp::{Gc, Il2CppClass, NonNullGc, Type};

use crate::types::{NoteLineLayer, reinterpret};
use crate::utils::{self, elements, list_items};

pub fn install() {
    install!(handle_all_notes_and_sliders_did_finish_time_slice,);
}

fn is_instance(object: Gc<BeatmapDataItem>, class: &Il2CppClass) -> bool {
    class.is_assignable_from(object.class())
}

/// `item as NoteData`: null when it is something else.
fn note(item: Gc<BeatmapDataItem>) -> Gc<NoteData> {
    is_instance(item, NoteData::class())
        .then(|| reinterpret(item))
        .unwrap_or_default()
}

/// `item as SliderData`: null when it is something else.
fn slider(item: Gc<BeatmapDataItem>) -> Gc<SliderData> {
    is_instance(item, SliderData::class())
        .then(|| reinterpret(item))
        .unwrap_or_default()
}

/// The slider inside a `SliderTailData` item, which nests in the processor.
/// `Il2CppClass::find` answers for nested classes by their own name.
fn slider_tail(item: Gc<BeatmapDataItem>) -> Option<Gc<SliderData>> {
    is_instance(item, BeatmapObjectsInTimeRowProcessor_SliderTailData::class())
        .then(|| reinterpret::<_, BeatmapObjectsInTimeRowProcessor_SliderTailData>(item).slider)
}

/// A `NoteLineLayer` typed field as its integer.
fn layer(field: &bs_cordl::GlobalNamespace::NoteLineLayer) -> i32 {
    // SAFETY: the enum is an `int` in memory.
    unsafe { *std::ptr::from_ref(field).cast::<i32>() }
}

fn note_layer(note: NonNullGc<NoteData>) -> i32 {
    layer(&note._noteLineLayer_k__BackingField)
}

fn before_jump_note_layer(note: NonNullGc<NoteData>) -> NoteLineLayer {
    NoteLineLayer(layer(&note._beforeJumpNoteLineLayer_k__BackingField))
}

fn set<T>(target: impl Into<Gc<T>>, name: &str, args: impl quest_hook::libil2cpp::Arguments<1>) {
    let _: Option<()> = utils::call_on(target.into(), name, args);
}

fn call0<T>(target: impl Into<Gc<T>>, name: &str) {
    let _: Option<()> = utils::call_on(target.into(), name, ());
}

#[hook("", "BeatmapObjectsInTimeRowProcessor", "HandleCurrentTimeSliceAllNotesAndSlidersDidFinishTimeSlice")]
fn handle_all_notes_and_sliders_did_finish_time_slice(
    this: &mut BeatmapObjectsInTimeRowProcessor,
    all_objects_time_slice: Gc<BeatmapObjectsInTimeRowProcessor_TimeSliceContainer_1<Gc<BeatmapDataItem>>>,
    _next_time_slice_time: f32,
) {
    let columns: Vec<Gc<List_1<Gc<NoteData>>>> =
        elements(this._notesInColumnsReusableProcessingListOfLists);
    for mut column in columns.iter().copied() {
        if let Some(column) = column.as_mut() {
            let _ = column.Clear();
        }
    }
    let items: Vec<Gc<BeatmapDataItem>> = all_objects_time_slice
        .as_ref()
        .map(|slice| list_items(slice._items))
        .unwrap_or_default();

    // Into each note's column, after the notes on higher line layers.
    for &item in &items {
        let Some(note) = NonNullGc::new(note(item)) else { continue };
        let line_index = note._lineIndex_k__BackingField;
        let Some(mut column) = columns.get(line_index.clamp(0, 3) as usize).copied() else {
            continue;
        };
        let mut added = false;
        for (j, existing) in list_items(column).into_iter().enumerate() {
            // The game's divide-by-zero leaves null notes in the lists.
            let Some(existing) = NonNullGc::new(existing) else {
                continue;
            };
            if note_layer(existing) > note_layer(note) {
                if let Some(column) = column.as_mut() {
                    let _ = column.Insert(j as i32, note.into());
                }
                added = true;
                break;
            }
        }
        if !added
            && let Some(column) = column.as_mut()
        {
            let _ = column.Add(note.into());
        }
    }
    for &column in &columns {
        let mut line_layer = 0;
        for note in list_items(column).into_iter().filter_map(NonNullGc::new) {
            set(note, "SetBeforeJumpNoteLineLayer", (NoteLineLayer(line_layer),));
            line_layer += 1;
        }
    }

    for &item in &items {
        let Some(head) = NonNullGc::new(slider(item)) else { continue };
        for &other in &items {
            let Some(note) = NonNullGc::new(note(other)) else { continue };
            if BeatmapObjectsInTimeRowProcessor::SliderHeadPositionOverlapsWithNote(head.into(), note.into())
                .unwrap_or(false)
            {
                set(head, "SetHasHeadNote", (true,));
                set(head, "SetHeadBeforeJumpLineLayer", (before_jump_note_layer(note),));
                // SAFETY: `SliderData.Type` is an `int` in memory, and Burst is 1.
                let burst =
                    unsafe { *std::ptr::from_ref(&head._sliderType_k__BackingField).cast::<i32>() == 1 };
                if burst {
                    call0(note, "ChangeToBurstSliderHead");
                } else {
                    call0(note, "MarkAsSliderHead");
                }
            }
        }
    }

    let tail_layer = |slider: Gc<SliderData>| {
        NoteLineLayer(
            slider
                .as_ref()
                .map_or(0, |slider| layer(&slider._tailBeforeJumpLineLayer_k__BackingField)),
        )
    };
    for &item in &items {
        let Some(head) = NonNullGc::new(slider(item)) else { continue };
        for &other in &items {
            let Some(second) = NonNullGc::new(slider(other)) else { continue };
            if head.as_gc() == second.as_gc() {
                continue;
            }
            if BeatmapObjectsInTimeRowProcessor::SliderHeadPositionOverlapsWithBurstTail(head.into(), second.into())
                .unwrap_or(false)
            {
                set(head, "SetHasHeadNote", (true,));
                set(head, "SetHeadBeforeJumpLineLayer", (tail_layer(second.into()),));
            }
        }
        for &other in &items {
            let Some(tail) = slider_tail(other) else { continue };
            if BeatmapObjectsInTimeRowProcessor::SliderHeadPositionOverlapsWithBurstTail(head.into(), tail)
                .unwrap_or(false)
            {
                set(head, "SetHasHeadNote", (true,));
                set(head, "SetHeadBeforeJumpLineLayer", (tail_layer(tail),));
            }
        }
    }

    for &item in &items {
        let Some(tail) = slider_tail(item) else { continue };
        for &other in &items {
            let Some(note) = NonNullGc::new(note(other)) else { continue };
            if BeatmapObjectsInTimeRowProcessor::SliderTailPositionOverlapsWithNote(tail, note.into())
                .unwrap_or(false)
            {
                set(tail, "SetHasTailNote", (true,));
                set(tail, "SetTailBeforeJumpLineLayer", (before_jump_note_layer(note),));
                call0(note, "MarkAsSliderTail");
            }
        }
    }
}
