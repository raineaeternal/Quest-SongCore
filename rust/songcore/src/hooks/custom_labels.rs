//! `CustomLabelHooks.cpp`: a custom level's own characteristic and difficulty
//! labels on the detail view's segmented controls, from the `Info.dat`
//! details. The controls show the game's names until the level is custom.

use std::ffi::CString;
use std::os::unix::ffi::OsStrExt;
use std::path::Path;

use bs_cordl::GlobalNamespace::{
    BeatmapCharacteristicSegmentedControlController, BeatmapDifficultyMethods,
    BeatmapDifficultySegmentedControlController, BeatmapLevel, StandardLevelDetailView,
};
use bs_cordl::HMUI::IconSegmentedControl_DataItem;
use bs_cordl::System::Collections::Generic::List_1;
use bs_cordl::System::Nullable_1;
use lapiz_rs::affinity_hook;
use lapiz_rs::zenject::DiContainer;
use log::{error, info};
use quest_hook::libil2cpp::{Gc, Il2CppArray, Il2CppClass, Il2CppObject, Il2CppString, NonNullGc};

use crate::bridge;
use crate::songs::{self, Level, RuntimeSongLoader, SongLoader};
use crate::types::{BeatmapKey, Characteristic, Difficulty, GameplayType};


pub fn install(container: &mut DiContainer) {
    install_in!(container, set_content, handle_characteristic_selected,);
}

/// Only custom levels carry the `Info.dat` details, so the library answers
/// for the C++'s cast to `CustomBeatmapLevel`.
fn custom_level(songs: &SongLoader, level: NonNullGc<BeatmapLevel>) -> Option<(std::path::PathBuf, Level)> {
    if !Il2CppClass::find("SongCore::SongLoader", "CustomBeatmapLevel")
        .is_some_and(|custom| custom.is_assignable_from(level.class()))
    {
        return None;
    }
    // SongCore gives every level it creates an id.
    songs.by_id(&level.levelID.to_string_lossy())
}

/// The view's key. `types::BeatmapKey` mirrors `bs_cordl`'s with the enums as
/// plain integers, which is what the game's values are.
fn beatmap_key(view: &StandardLevelDetailView) -> BeatmapKey {
    let key = &view._beatmapKey_k__BackingField;
    BeatmapKey {
        characteristic: Characteristic(key.characteristic as i32),
        difficulty: Difficulty(key.difficulty as i32),
        level_id: key.levelId,
        gameplay_type: GameplayType(key.gameplayType as i32),
    }
}

#[affinity_hook("", "StandardLevelDetailView", "SetContent")]
#[inject(RuntimeSongLoader)]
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
    let Some(songs) = songs::of(set_content.injected()) else {
        return;
    };
    let Some((path, custom)) = level.as_nonnull().and_then(|level| custom_level(&songs, level)) else {
        return;
    };
    if let Some(control) = this._beatmapCharacteristicSegmentedControlController.as_nonnull() {
        set_characteristic_labels(&songs, control, &path, &custom);
    }
    if let Some(control) = this._beatmapDifficultySegmentedControlController.as_nonnull() {
        set_difficulty_labels(&songs, control, &custom, &beatmap_key(this));
    }
}

/// After a characteristic is selected, the difficulty labels are set again.
#[affinity_hook(
    "",
    "StandardLevelDetailView",
    "HandleBeatmapCharacteristicSegmentedControlControllerDidSelectBeatmapCharacteristic"
)]
#[inject(RuntimeSongLoader)]
fn handle_characteristic_selected(
    this: &mut StandardLevelDetailView,
    controller: Gc<BeatmapCharacteristicSegmentedControlController>,
    characteristic: Characteristic,
) {
    handle_characteristic_selected.original(this, controller, characteristic);
    let Some(songs) = songs::of(handle_characteristic_selected.injected()) else {
        return;
    };
    let level = this._beatmapLevel.as_nonnull();
    let Some((_, custom)) = level.and_then(|level| custom_level(&songs, level)) else {
        return;
    };
    if let Some(control) = this._beatmapDifficultySegmentedControlController.as_nonnull() {
        set_difficulty_labels(&songs, control, &custom, &beatmap_key(this));
    }
}

fn set_characteristic_labels(
    songs: &SongLoader,
    control: NonNullGc<BeatmapCharacteristicSegmentedControlController>,
    level_path: &Path,
    level: &Level,
) {
    let Some(details) = level.object.details.as_ref() else {
        return;
    };
    let Some(mut segmented) = control._segmentedControl.as_nonnull() else {
        return;
    };
    // The same C# list, with the enum as a plain integer.
    let available = match control
        ._currentlyAvailableBeatmapCharacteristics
        .cast::<List_1<Characteristic>>()
    {
        Ok(list) => list.as_nonnull(),
        Err(error) => return error!("Unexpected characteristic list: {error}"),
    };
    let Some(available) = available else {
        return;
    };
    let available = &available._items.as_slice()[..available._size as usize];
    let mut success = !available.is_empty();
    let selected = segmented._selectedCellNumber;
    let mut items: Vec<Gc<IconSegmentedControl_DataItem>> = Vec::new();

    for &characteristic in available {
        let Some(info) = songs.characteristics.by_characteristic(characteristic) else {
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
        let mut icon = info.icon.map(|icon| icon.as_gc()).unwrap_or_default();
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
        match IconSegmentedControl_DataItem::New(icon, Il2CppString::new(label), true) {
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
    if let Err(error) = segmented.SetData(Il2CppArray::new(items)) {
        error!("IconSegmentedControl.SetData threw: {error:?}");
        return;
    }
    let _ = segmented.SelectCellWithNumber(selected);
}

fn set_difficulty_labels(
    songs: &SongLoader,
    control: NonNullGc<BeatmapDifficultySegmentedControlController>,
    level: &Level,
    key: &BeatmapKey,
) {
    let Some(details) = level.object.details.as_ref() else {
        return;
    };
    let Some(mut segmented) = control._difficultySegmentedControl.as_nonnull() else {
        return;
    };
    let Some(info) = songs.characteristics.by_characteristic(key.characteristic) else {
        error!("Unknown characteristic, cannot set custom difficulty labels");
        return;
    };
    // The same C# list, with the enum as a plain integer.
    let difficulties = match control._difficulties.cast::<List_1<Difficulty>>() {
        Ok(list) => list.as_nonnull(),
        Err(error) => return error!("Unexpected difficulty list: {error}"),
    };
    let Some(difficulties) = difficulties else {
        return;
    };
    let difficulties = &difficulties._items.as_slice()[..difficulties._size as usize];
    let mut success = !difficulties.is_empty();
    let selected = segmented._selectedCellNumber;
    let Some(mut labels) = List_1::<Gc<Il2CppString>>::New_0()
        .ok()
        .and_then(|labels| labels.as_nonnull())
    else {
        return;
    };

    for &difficulty in difficulties {
        let Some(level_difficulty) = details.difficulty(&info.serialized_name, difficulty.0) else {
            success = false;
            break;
        };
        let label = match level_difficulty.custom_diff_label.as_deref() {
            Some(label) if !label.is_empty() => Il2CppString::new(label),
            _ => difficulty_name(difficulty),
        };
        if let Err(error) = labels.Add(label) {
            error!("Adding a label threw: {error:?}");
            success = false;
            break;
        }
    }

    if !success {
        return;
    }
    if let Err(error) = segmented.SetTexts(labels.as_gc().type_cast(), Gc::null()) {
        error!("TextSegmentedControl.SetTexts threw: {error:?}");
        return;
    }
    let _ = segmented.SelectCellWithNumber(selected);
}

/// The difficulty's game name, or null when the game does not declare it.
fn difficulty_name(difficulty: Difficulty) -> Gc<Il2CppString> {
    difficulty
        .declared()
        .and_then(|difficulty| BeatmapDifficultyMethods::Name(difficulty).ok())
        .unwrap_or_default()
}
