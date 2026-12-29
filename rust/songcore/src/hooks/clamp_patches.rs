//! `ClampPatchesHooks.cpp`: a copy of the game's time slice processing that
//! clamps the line index. Custom maps use line indices outside 0 to 3, which
//! the game uses straight into a list of columns. `negative_note_jump_speed.rs` holds the
//! other clamp patch.
//!
//! The game's divide-by-zero bug leaves nulls in the lists, so the hook drops
//! them before `process`.

use anyhow::Result;
use bs_cordl::GlobalNamespace::{
    BeatmapDataItem, BeatmapObjectsInTimeRowProcessor,
    BeatmapObjectsInTimeRowProcessor_SliderTailData,
    BeatmapObjectsInTimeRowProcessor_TimeSliceContainer_1, NoteData, NoteLineLayer, SliderData,
    SliderData_Type,
};
use bs_cordl::System::Collections::Generic::List_1;
use log::error;
use quest_hook::hook;
use quest_hook::libil2cpp::{Gc, NonNullGc};

use crate::utils::ExceptionText;

pub fn install() {
    install!(handle_all_notes_and_sliders_did_finish_time_slice);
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
    if let Err(error) = process(columns, objects) {
        error!("Cannot process the notes of a time slice: {error:#}");
    }
}

fn process(
    mut columns: Vec<NonNullGc<List_1<Gc<NoteData>>>>,
    objects: Vec<NonNullGc<BeatmapDataItem>>,
) -> Result<()> {
    use BeatmapObjectsInTimeRowProcessor as Processor;

    let notes: Vec<NonNullGc<NoteData>> =
        objects.iter().filter_map(|object| object.cast().ok()).collect();
    let sliders: Vec<NonNullGc<SliderData>> =
        objects.iter().filter_map(|object| object.cast().ok()).collect();
    // The sliders whose tails are in this slice.
    let tails: Vec<NonNullGc<SliderData>> = objects
        .iter()
        .filter_map(|object| object.cast::<BeatmapObjectsInTimeRowProcessor_SliderTailData>().ok())
        .filter_map(|tail| tail.slider.as_nonnull())
        .collect();

    // The game reuses the lists for each slice.
    for column in &mut columns {
        column.Clear().exception_text()?;
    }

    // Into each note's column, after the notes on higher line layers.
    for &(mut note) in &notes {
        let line_index = note.get_lineIndex().exception_text()?;
        let Some(column) = columns.get_mut(line_index.clamp(0, 3) as usize) else {
            continue;
        };
        let layer = note.get_noteLineLayer().exception_text()? as i32;
        let mut index = 0;
        for mut existing in notes_in(column) {
            if existing.get_noteLineLayer().exception_text()? as i32 > layer {
                break;
            }
            index += 1;
        }
        column.Insert(index, note.into()).exception_text()?;
    }
    // Notes in a column are stacked from the bottom before they jump.
    for column in &columns {
        for (index, mut note) in notes_in(column).enumerate() {
            note.SetBeforeJumpNoteLineLayer(line_layer(index)).exception_text()?;
        }
    }

    // Sliders that start on a note start at its layer.
    for &(mut head) in &sliders {
        for &(mut note) in &notes {
            let overlaps = Processor::SliderHeadPositionOverlapsWithNote(head.into(), note.into());
            if !overlaps.exception_text()? {
                continue;
            }
            head.SetHasHeadNote(true).exception_text()?;
            let layer = note.get_beforeJumpNoteLineLayer().exception_text()?;
            head.SetHeadBeforeJumpLineLayer(layer).exception_text()?;
            match head.get_sliderType().exception_text()? {
                SliderData_Type::Burst => note.ChangeToBurstSliderHead().exception_text()?,
                _ => note.MarkAsSliderHead().exception_text()?,
            };
        }
    }

    // Sliders that start on the tail of a burst start at its layer.
    for &(mut head) in &sliders {
        let this = head.as_gc();
        let others = sliders.iter().filter(|other| other.as_gc() != this);
        for &(mut tail) in others.chain(&tails) {
            let overlaps =
                Processor::SliderHeadPositionOverlapsWithBurstTail(head.into(), tail.into());
            if !overlaps.exception_text()? {
                continue;
            }
            head.SetHasHeadNote(true).exception_text()?;
            let layer = tail.get_tailBeforeJumpLineLayer().exception_text()?;
            head.SetHeadBeforeJumpLineLayer(layer).exception_text()?;
        }
    }

    // Sliders that end on a note end at its layer.
    for &(mut tail) in &tails {
        for &(mut note) in &notes {
            let overlaps = Processor::SliderTailPositionOverlapsWithNote(tail.into(), note.into());
            if !overlaps.exception_text()? {
                continue;
            }
            tail.SetHasTailNote(true).exception_text()?;
            let layer = note.get_beforeJumpNoteLineLayer().exception_text()?;
            tail.SetTailBeforeJumpLineLayer(layer).exception_text()?;
            note.MarkAsSliderTail().exception_text()?;
        }
    }
    Ok(())
}

/// The notes of a column. `process` only puts in ones that are not null.
fn notes_in(column: &List_1<Gc<NoteData>>) -> impl Iterator<Item = NonNullGc<NoteData>> {
    column._items.as_slice()[..column._size as usize].iter().filter_map(Gc::as_nonnull)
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
