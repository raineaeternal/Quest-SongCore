//! `ClampPatchesHooks.cpp`: a copy of the game's time slice processing that
//! clamps the line index. Custom maps use line indices outside 0 to 3, which
//! the game uses straight into a list of columns. `movement.rs` holds the
//! other clamp patch.
//!
//! The game's divide-by-zero bug leaves nulls in the lists, so the hook drops
//! them before `process`.

use bs_cordl::GlobalNamespace::{
    BeatmapDataItem, BeatmapObjectsInTimeRowProcessor,
    BeatmapObjectsInTimeRowProcessor_SliderTailData,
    BeatmapObjectsInTimeRowProcessor_TimeSliceContainer_1, NoteData, NoteLineLayer, SliderData,
    SliderData_Type,
};
use bs_cordl::System::Collections::Generic::List_1;
use quest_hook::hook;
use quest_hook::libil2cpp::{Gc, NonNullGc};

pub fn install() {
    install!(handle_all_notes_and_sliders_did_finish_time_slice,);
}

/// The layer of the note at `index` in its column. The game declares none past
/// `Layer4`, so the notes above it share that one.
fn line_layer(index: usize) -> NoteLineLayer {
    match index {
        0 => NoteLineLayer::Base,
        1 => NoteLineLayer::Upper,
        2 => NoteLineLayer::Top,
        3 => NoteLineLayer::Layer3,
        _ => NoteLineLayer::Layer4,
    }
}

fn is_above(mut note: NonNullGc<NoteData>, mut other: NonNullGc<NoteData>) -> bool {
    match (note.get_noteLineLayer(), other.get_noteLineLayer()) {
        (Ok(layer), Ok(other)) => layer as i32 > other as i32,
        _ => false,
    }
}

#[hook(
    "",
    "BeatmapObjectsInTimeRowProcessor",
    "HandleCurrentTimeSliceAllNotesAndSlidersDidFinishTimeSlice"
)]
fn handle_all_notes_and_sliders_did_finish_time_slice(
    this: &mut BeatmapObjectsInTimeRowProcessor,
    all_objects_time_slice: Gc<
        BeatmapObjectsInTimeRowProcessor_TimeSliceContainer_1<Gc<BeatmapDataItem>>,
    >,
    _next_time_slice_time: f32,
) {
    let Some(columns) = this
        ._notesInColumnsReusableProcessingListOfLists
        .as_nonnull()
        .and_then(|columns| columns.as_slice().iter().map(Gc::as_nonnull).collect())
    else {
        return;
    };
    let Some(slice) = all_objects_time_slice
        .as_nonnull()
        .and_then(|slice| slice._items.as_nonnull())
    else {
        return;
    };
    let objects = slice._items.as_slice()[..slice._size as usize]
        .iter()
        .filter_map(Gc::as_nonnull)
        .collect();
    process(columns, objects);
}

fn process(
    mut columns: Vec<NonNullGc<List_1<Gc<NoteData>>>>,
    objects: Vec<NonNullGc<BeatmapDataItem>>,
) {
    let notes: Vec<NonNullGc<NoteData>> = objects
        .iter()
        .filter_map(|object| object.cast().ok())
        .collect();
    let sliders: Vec<NonNullGc<SliderData>> = objects
        .iter()
        .filter_map(|object| object.cast().ok())
        .collect();
    // The sliders whose tails are in this slice.
    let tails: Vec<NonNullGc<SliderData>> = objects
        .iter()
        .filter_map(|object| {
            object
                .cast::<BeatmapObjectsInTimeRowProcessor_SliderTailData>()
                .ok()
        })
        .filter_map(|tail| tail.slider.as_nonnull())
        .collect();

    for column in &mut columns {
        let _ = column.Clear();
    }

    // Into each note's column, after the notes on higher line layers.
    for &(mut note) in &notes {
        let Ok(line_index) = note.get_lineIndex() else {
            continue;
        };
        let Some(column) = columns.get_mut(line_index.clamp(0, 3) as usize) else {
            continue;
        };
        let above = column._items.as_slice()[..column._size as usize]
            .iter()
            .position(|existing| {
                existing
                    .as_nonnull()
                    .is_some_and(|existing| is_above(existing, note))
            });
        let _ = match above {
            Some(index) => column.Insert(index as i32, note.into()),
            None => column.Add(note.into()),
        };
    }
    for column in &columns {
        let notes = column._items.as_slice()[..column._size as usize].iter();
        for (index, mut note) in notes.filter_map(Gc::as_nonnull).enumerate() {
            let _ = note.SetBeforeJumpNoteLineLayer(line_layer(index));
        }
    }

    for &(mut head) in &sliders {
        for &(mut note) in &notes {
            if BeatmapObjectsInTimeRowProcessor::SliderHeadPositionOverlapsWithNote(
                head.into(),
                note.into(),
            )
            .unwrap_or(false)
            {
                let _ = head.SetHasHeadNote(true);
                if let Ok(layer) = note.get_beforeJumpNoteLineLayer() {
                    let _ = head.SetHeadBeforeJumpLineLayer(layer);
                }
                let _ = match head.get_sliderType() {
                    Ok(SliderData_Type::Burst) => note.ChangeToBurstSliderHead(),
                    _ => note.MarkAsSliderHead(),
                };
            }
        }
    }

    for &(mut head) in &sliders {
        let this = head.as_gc();
        let others = sliders.iter().filter(|other| other.as_gc() != this);
        for &(mut tail) in others.chain(&tails) {
            if BeatmapObjectsInTimeRowProcessor::SliderHeadPositionOverlapsWithBurstTail(
                head.into(),
                tail.into(),
            )
            .unwrap_or(false)
            {
                let _ = head.SetHasHeadNote(true);
                if let Ok(layer) = tail.get_tailBeforeJumpLineLayer() {
                    let _ = head.SetHeadBeforeJumpLineLayer(layer);
                }
            }
        }
    }

    for &(mut tail) in &tails {
        for &(mut note) in &notes {
            if BeatmapObjectsInTimeRowProcessor::SliderTailPositionOverlapsWithNote(
                tail.into(),
                note.into(),
            )
            .unwrap_or(false)
            {
                let _ = tail.SetHasTailNote(true);
                if let Ok(layer) = note.get_beforeJumpNoteLineLayer() {
                    let _ = tail.SetTailBeforeJumpLineLayer(layer);
                }
                let _ = note.MarkAsSliderTail();
            }
        }
    }
}
