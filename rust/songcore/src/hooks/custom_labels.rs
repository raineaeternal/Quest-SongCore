//! `CustomLabelHooks.cpp`: a custom level's own characteristic and difficulty
//! labels on the detail view's segmented controls, from the `Info.dat`
//! details. The controls show the game's names until the level is custom.

use std::ffi::CString;
use std::iter::repeat_n;
use std::os::unix::ffi::OsStrExt;
use std::path::Path;

use anyhow::{Context, Result};
use bs_cordl::GlobalNamespace::{
    BeatmapCharacteristic, BeatmapCharacteristicSegmentedControlController,
    BeatmapDifficultyMethods, BeatmapLevel, PlayerData, StandardLevelDetailView,
};
use bs_cordl::HMUI::IconSegmentedControl_DataItem;
use bs_cordl::System::Collections::Generic::{HashSet_1, List_1};
use bs_cordl::System::Nullable_1;
use bs_cordl::UnityEngine::Sprite;
use bs_cordl::Zenject::DiContainer;
use lapiz_rs::affinity_hook;
use log::error;
use quest_hook::libil2cpp::{Gc, Il2CppArray, Il2CppString};

use crate::bridge;
use crate::runtime::assert_main_thread;
use crate::songs::{CustomLevel, RuntimeSongLoader, SongLoader};
use crate::types::{BeatmapKey, Characteristic, Difficulty, DifficultyMask};
use crate::utils::ExceptionText;

pub fn install(container: &mut DiContainer) {
    install_in!(container, set_content, handle_characteristic_selected,);
}

#[affinity_hook(
    StandardLevelDetailView::SetContent_BeatmapLevel_BeatmapDifficultyMask_HashSet_1_BeatmapDifficulty_Nullable_1_PlayerData0,
    method = "SetContent"
)]
#[inject(RuntimeSongLoader)]
fn set_content(
    this: &mut StandardLevelDetailView,
    level: Gc<BeatmapLevel>,
    #[untyped] allowed_difficulty_mask: DifficultyMask,
    not_allowed_characteristics: Gc<HashSet_1<BeatmapCharacteristic>>,
    #[untyped] default_difficulty: Difficulty,
    #[untyped] default_characteristic: Nullable_1<Characteristic>,
    player_data: Gc<PlayerData>,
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
    let Some(songs) = SongLoader::of(set_content.injected()) else {
        return;
    };
    let Some(custom) = songs.level_of(level) else {
        return;
    };
    if let Err(error) = set_characteristic_labels(&songs, this, &custom) {
        error!("Cannot set the characteristic labels: {error:#}");
    }
    if let Err(error) = set_difficulty_labels(&songs, this, &custom) {
        error!("Cannot set the difficulty labels: {error:#}");
    }
}

/// After a characteristic is selected, the difficulty labels are set again.
#[affinity_hook(StandardLevelDetailView::HandleBeatmapCharacteristicSegmentedControlControllerDidSelectBeatmapCharacteristic)]
#[inject(RuntimeSongLoader)]
fn handle_characteristic_selected(
    this: &mut StandardLevelDetailView,
    controller: Gc<BeatmapCharacteristicSegmentedControlController>,
    #[untyped] characteristic: Characteristic,
) {
    handle_characteristic_selected.original(this, controller, characteristic);
    let Some(songs) = SongLoader::of(handle_characteristic_selected.injected()) else {
        return;
    };
    let Some(custom) = songs.level_of(this._beatmapLevel) else {
        return;
    };
    if let Err(error) = set_difficulty_labels(&songs, this, &custom) {
        error!("Cannot set the difficulty labels: {error:#}");
    }
}

/// Leaves the game's labels if the level does not have all that are shown.
fn set_characteristic_labels(
    songs: &SongLoader,
    view: &StandardLevelDetailView,
    level: &CustomLevel,
) -> Result<()> {
    let Some(control) = view._beatmapCharacteristicSegmentedControlController.as_ref() else {
        return Ok(());
    };
    let Some(mut segmented) = control._segmentedControl.as_nonnull() else {
        return Ok(());
    };
    // The same C# list, with the enum as a plain integer.
    let available = control._currentlyAvailableBeatmapCharacteristics.cast::<List_1<Characteristic>>()?;
    let Some(available) = available.as_ref().filter(|list| list._size > 0) else {
        return Ok(());
    };
    let available = &available._items.as_slice()[..available._size as usize];

    let mut items = Il2CppArray::new(repeat_n(Gc::null(), available.len()));
    for (index, &characteristic) in available.iter().enumerate() {
        let Some(info) = songs.characteristics.by_characteristic(characteristic) else {
            return Ok(());
        };
        let Some(details) = level.characteristic_details(&info.serialized_name) else {
            return Ok(());
        };
        let label = details.label.as_deref().unwrap_or(&info.serialized_name);
        let own_icon = details.icon.as_deref().filter(|file| !file.is_empty());
        let mut icon = own_icon.map(|file| load_icon(&level.folder.join(file))).unwrap_or_default();
        if icon.is_null() {
            icon = info.icon();
        }
        let item = IconSegmentedControl_DataItem::New(icon, Il2CppString::new(label), true).exception_text()?;
        items.set(index, item);
    }

    let selected = segmented._selectedCellNumber;
    segmented.SetData(items).exception_text()?;
    segmented.SelectCellWithNumber(selected).exception_text()?;
    Ok(())
}

/// Null if there is no such file.
fn load_icon(path: &Path) -> Gc<Sprite> {
    // Unity only makes sprites there.
    assert_main_thread();
    // A path with a null in it is no file either.
    let path = CString::new(path.as_os_str().as_bytes()).unwrap_or_default();
    // SAFETY: `path` is null-terminated and lives this long.
    unsafe { bridge::sc_icon_for_path(path.as_ptr()) }
}

/// As [`set_characteristic_labels`], for the selected characteristic.
fn set_difficulty_labels(
    songs: &SongLoader,
    view: &StandardLevelDetailView,
    level: &CustomLevel,
) -> Result<()> {
    let Some(control) = view._beatmapDifficultySegmentedControlController.as_ref() else {
        return Ok(());
    };
    let Some(mut segmented) = control._difficultySegmentedControl.as_nonnull() else {
        return Ok(());
    };
    let key = BeatmapKey::of(&view._beatmapKey_k__BackingField);
    let info = songs.characteristics.by_characteristic(key.characteristic);
    let info = info.context("unknown characteristic")?;
    // The same C# list, with the enum as a plain integer.
    let difficulties = control._difficulties.cast::<List_1<Difficulty>>()?;
    let Some(difficulties) = difficulties.as_ref().filter(|list| list._size > 0) else {
        return Ok(());
    };
    let difficulties = &difficulties._items.as_slice()[..difficulties._size as usize];

    let mut labels = List_1::<Gc<Il2CppString>>::New_0().exception_text()?;
    for &difficulty in difficulties {
        let Some(in_info) = difficulty.in_info() else {
            return Ok(());
        };
        let Some(details) = level.difficulty_details(&info.serialized_name, in_info) else {
            return Ok(());
        };
        let label = match details.difficulty_label.as_deref() {
            Some(label) if !label.trim().is_empty() => {
                // Zero-width spaces, so that it is not read as rich text.
                Il2CppString::new(label.replace('<', "<\u{200B}").replace('>', "\u{200B}>"))
            }
            _ => difficulty_name(difficulty)?,
        };
        labels.Add(label).exception_text()?;
    }

    let selected = segmented._selectedCellNumber;
    segmented.SetTexts(labels.type_cast(), Gc::null()).exception_text()?;
    segmented.SelectCellWithNumber(selected).exception_text()?;
    Ok(())
}

/// The game's name for it, or null when the game does not declare it.
fn difficulty_name(difficulty: Difficulty) -> Result<Gc<Il2CppString>> {
    match difficulty.declared() {
        Some(difficulty) => BeatmapDifficultyMethods::Name(difficulty).exception_text(),
        None => Ok(Gc::null()),
    }
}
