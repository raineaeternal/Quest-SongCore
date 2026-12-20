//! `CustomLabelHooks.cpp`: a custom level's own characteristic and difficulty
//! labels on the detail view's segmented controls, from the `Info.dat`
//! details. The controls show the game's names until the level is custom.

use std::ffi::CString;
use std::os::unix::ffi::OsStrExt;
use std::path::Path;

use bs_cordl::GlobalNamespace::{
    BeatmapCharacteristicSegmentedControlController, BeatmapDifficultySegmentedControlController,
    BeatmapLevel, StandardLevelDetailView,
};
use bs_cordl::HMUI::IconSegmentedControl_DataItem;
use bs_cordl::System::Collections::Generic::{IReadOnlyList_1, List_1};
use bs_cordl::System::Nullable_1;
use log::{error, info};
use quest_hook::hook;
use quest_hook::libil2cpp::{Gc, Il2CppArray, Il2CppClass, Il2CppString};

use crate::bridge;
use crate::characteristics;
use crate::songs::{self, Level};
use crate::types::{BeatmapKey, Characteristic, Difficulty, reinterpret};
use crate::utils::{self, call_static, list_items, read_or_empty, string};

pub fn install() {
    install!(set_content, handle_characteristic_selected,);
}

/// Only custom levels carry the `Info.dat` details, so the library answers
/// for the C++'s cast to `CustomBeatmapLevel`.
fn custom_level(level: Gc<BeatmapLevel>) -> Option<(std::path::PathBuf, Level)> {
    let level = level.as_ref()?;
    if !Il2CppClass::find("SongCore::SongLoader", "CustomBeatmapLevel")
        .is_some_and(|custom| custom.is_assignable_from(level.class()))
    {
        return None;
    }
    songs::by_id_located(&read_or_empty(level.levelID))
}

/// The view's key. `types::BeatmapKey` mirrors `bs_cordl`'s with the enums as
/// plain integers, which is what the game's values are.
fn beatmap_key(view: &StandardLevelDetailView) -> BeatmapKey {
    // SAFETY: the mirror has the same fields, in order, all ints and pointers.
    unsafe { std::ptr::read(&view._beatmapKey_k__BackingField as *const _ as *const BeatmapKey) }
}

#[hook("", "StandardLevelDetailView", "SetContent")]
fn set_content(
    this: &mut StandardLevelDetailView,
    level: Gc<BeatmapLevel>,
    allowed_difficulty_mask: crate::types::DifficultyMask,
    not_allowed_characteristics: Gc<Il2CppObject>,
    default_difficulty: Difficulty,
    default_characteristic: Nullable_1<Characteristic>,
    player_data: Gc<Il2CppObject>,
) {
    set_content.original(
        this,
        level,
        allowed_difficulty_mask,
        not_allowed_characteristics,
        default_difficulty,
        default_characteristic,
        player_data,
    );
    let Some((path, custom)) = custom_level(level) else {
        return;
    };
    set_characteristic_labels(this._beatmapCharacteristicSegmentedControlController, &path, &custom);
    set_difficulty_labels(this._beatmapDifficultySegmentedControlController, &custom, &beatmap_key(this));
}

/// After a characteristic is selected, the difficulty labels are set again.
#[hook(
    "",
    "StandardLevelDetailView",
    "HandleBeatmapCharacteristicSegmentedControlControllerDidSelectBeatmapCharacteristic"
)]
fn handle_characteristic_selected(
    this: &mut StandardLevelDetailView,
    controller: Gc<BeatmapCharacteristicSegmentedControlController>,
    characteristic: Characteristic,
) {
    handle_characteristic_selected.original(this, controller, characteristic);
    let Some((_, custom)) = custom_level(this._beatmapLevel) else {
        return;
    };
    set_difficulty_labels(this._beatmapDifficultySegmentedControlController, &custom, &beatmap_key(this));
}

fn set_characteristic_labels(
    control: Gc<BeatmapCharacteristicSegmentedControlController>,
    level_path: &Path,
    level: &Level,
) {
    let Some(details) = level.details.as_ref() else {
        return;
    };
    let Some(control) = control.as_mut() else {
        return;
    };
    let available = list_items(reinterpret::<_, List_1<Characteristic>>(
        control._currentlyAvailableBeatmapCharacteristics,
    ));
    let mut success = !available.is_empty();
    let selected = control._segmentedControl.as_ref().map_or(0, |control| control._selectedCellNumber);
    let mut items: Vec<Gc<IconSegmentedControl_DataItem>> = Vec::new();

    for characteristic in available {
        let Some(info) = characteristics::by_characteristic(characteristic) else {
            success = false;
            break;
        };
        info!("Setting custom label for characteristic: {}", info.serialized_name);
        let Some(characteristic) = details.characteristic(&info.serialized_name) else {
            success = false;
            break;
        };
        let label = characteristic
            .characteristic_label
            .as_deref()
            .unwrap_or(&characteristic.characteristic_name);
        let mut icon = info.icon.map(|icon| icon.as_weak()).unwrap_or_default();
        if let Some(file) = characteristic
            .characteristic_icon_image_file_name
            .as_deref()
            .filter(|file| !file.is_empty())
        {
            // The cached, per-level icon replaces the characteristic's own,
            // as long as it exists; the C++ left a null icon in place.
            let path = CString::new(level_path.join(file).as_os_str().as_bytes()).unwrap_or_default();
            // SAFETY: `path` is null-terminated and lives this long.
            let loaded = unsafe { bridge::sc_icon_for_path(path.as_ptr()) };
            if !loaded.is_null() {
                icon = loaded;
            }
        }
        match IconSegmentedControl_DataItem::New(icon, string(label), true) {
            Ok(item) => items.push(item),
            Err(error) => {
                error!("IconSegmentedControl.DataItem failed: {error:?}");
                success = false;
                break;
            }
        }
    }

    if !success {
        return;
    }
    let Some(mut segmented) = control._segmentedControl else {
        return;
    };
    let Some(segmented) = segmented.as_mut() else {
        return;
    };
    if let Err(error) = segmented.SetData(Il2CppArray::new(items)) {
        error!("IconSegmentedControl.SetData threw: {error:?}");
        return;
    }
    let _ = segmented.SelectCellWithNumber(selected);
}

fn set_difficulty_labels(
    control: Gc<BeatmapDifficultySegmentedControlController>,
    level: &Level,
    key: &BeatmapKey,
) {
    let Some(details) = level.details.as_ref() else {
        return;
    };
    let Some(control) = control.as_mut() else {
        return;
    };
    let Some(info) = characteristics::by_characteristic(key.characteristic) else {
        error!("Characteristics are uninitialized, cannot set custom difficulty labels");
        return;
    };
    let difficulties = list_items(reinterpret::<_, List_1<Difficulty>>(control._difficulties));
    let mut success = !difficulties.is_empty();
    let selected = control
        ._difficultySegmentedControl
        .as_ref()
        .map_or(0, |control| control._selectedCellNumber);
    let Ok(mut labels) = List_1::<Gc<Il2CppString>>::New_0() else {
        return;
    };

    for difficulty in difficulties {
        let Some(level_difficulty) = details.difficulty(&info.serialized_name, difficulty.0) else {
            success = false;
            break;
        };
        let label = match level_difficulty.custom_diff_label.as_deref() {
            Some(label) if !label.is_empty() => string(label),
            _ => difficulty_name(difficulty),
        };
        if let Some(labels) = labels.as_mut()
            && let Err(error) = labels.Add(label)
        {
            error!("Adding a label threw: {error:?}");
            success = false;
            break;
        }
    }

    if !success {
        return;
    }
    let Some(mut segmented) = control._difficultySegmentedControl else {
        return;
    };
    let Some(segmented) = segmented.as_mut() else {
        return;
    };
    let texts: Gc<IReadOnlyList_1<Gc<Il2CppString>>> = reinterpret(labels);
    if let Err(error) = segmented.SetTexts(texts, Gc::null()) {
        error!("TextSegmentedControl.SetTexts threw: {error:?}");
        return;
    }
    let _ = segmented.SelectCellWithNumber(selected);
}

/// The difficulty's game name, `BeatmapDifficultyMethods.Name`.
fn difficulty_name(difficulty: Difficulty) -> Gc<Il2CppString> {
    call_static("", "BeatmapDifficultyMethods", "Name", (difficulty,)).unwrap_or_default()
}
