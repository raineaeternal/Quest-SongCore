//! Keeps the legacy BPM event out of the game's conversion of pre-V2.5 maps.

use bs_cordl::BeatmapSaveDataVersion2_6_0AndEarlier::{BeatmapSaveData, EventData};
use quest_hook::hook;

pub fn install() {
    install!(convert_pre_v2_5,);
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
