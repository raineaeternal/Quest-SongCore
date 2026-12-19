//! `CustomLabelHooks.cpp`, `SongDetailDisplayHooks.cpp`,
//! `NoDownloadIconOnCustomPacksHooks.cpp` and the `ShowContent` hook of
//! `PlayButtonsUpdater.cpp`.

use std::sync::atomic::Ordering;

use bs_cordl::GlobalNamespace::{
    AnnotatedBeatmapLevelCollectionCell, BeatmapCharacteristicSegmentedControlController,
    BeatmapDifficultySegmentedControlController, BeatmapLevel, LevelListTableCell, StandardLevelDetailView,
    StandardLevelDetailViewController_ContentType,
};
use bs_cordl::HMUI::{IconSegmentedControl_DataItem, SegmentedControl};
use bs_cordl::System::Collections::Generic::{IReadOnlyList_1, List_1};
use bs_cordl::System::Nullable_1;
use bs_cordl::TMPro::TextMeshProUGUI;
use bs_cordl::UnityEngine::UI::Button;
use bs_cordl::UnityEngine::{Color, Vector3};
use log::{error, info};
use quest_hook::hook;
use quest_hook::libil2cpp::{Gc, Il2CppArray, Il2CppObject, Il2CppString};
use songcore_core::songs::{self, Level};
use songcore_core::types::{BeatmapKey, Characteristic, Difficulty, DifficultyMask};
use songcore_core::util;
use songcore_core::{CUSTOM_LEVEL_PACK_PREFIX, characteristics};
use songcore_ui::{icons, play_buttons};

pub fn install() {
    install!(
        show_content,
        set_content,
        handle_characteristic_selected,
        set_data_from_level_async,
        refresh_availability_async,
    );
}

#[hook("", "StandardLevelDetailView", "ShowContent")]
fn show_content(
    this: &mut StandardLevelDetailView,
    content_type: StandardLevelDetailViewController_ContentType,
    progress: f32,
) {
    let owned_and_ready = matches!(content_type, StandardLevelDetailViewController_ContentType::OwnedAndReady);
    show_content.original(this, content_type, progress);

    if owned_and_ready {
        set_interactable(this._practiceButton, play_buttons::IS_PRACTICE_BUTTON_INTERACTABLE.load(Ordering::Relaxed));
        set_interactable(this._actionButton, play_buttons::IS_PLAY_BUTTON_INTERACTABLE.load(Ordering::Relaxed));
    }
}

fn set_interactable(mut button: Gc<Button>, interactable: bool) {
    if let Some(button) = button.as_mut()
        && let Err(error) = button.set_interactable(interactable)
    {
        error!("Button.set_interactable threw: {error:?}");
    }
}

#[hook("", "StandardLevelDetailView", "SetContent")]
fn set_content(
    this: &mut StandardLevelDetailView,
    level: Gc<BeatmapLevel>,
    allowed_difficulty_mask: DifficultyMask,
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

    let Some(custom) = songs::level_by_object(level) else {
        return;
    };
    set_characteristic_labels(this._beatmapCharacteristicSegmentedControlController, &custom);
    if let Some(key) = beatmap_key(this) {
        set_difficulty_labels(this._beatmapDifficultySegmentedControlController, &custom, &key);
    }
}

// After a characteristic is selected, the difficulty labels are set again.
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

    let Some(custom) = songs::level_by_object(this._beatmapLevel) else {
        return;
    };
    if let Some(key) = beatmap_key(this) {
        set_difficulty_labels(this._beatmapDifficultySegmentedControlController, &custom, &key);
    }
}

fn beatmap_key(view: &mut StandardLevelDetailView) -> Option<BeatmapKey> {
    util::call(util::object(view), "get_beatmapKey", ())
}

/// The elements of a `List<T>` over a game enum, read as its mirror `U`.
fn list_elements<T, U>(list: Gc<List_1<T>>) -> Vec<U>
where
    U: for<'a> quest_hook::libil2cpp::Type<Held<'a> = U> + Copy,
    T: quest_hook::libil2cpp::Type,
{
    super::gameplay::list_items(util::cast::<_, List_1<U>>(list))
}

fn selected_cell_number(control: &mut SegmentedControl) -> i32 {
    control.get_selectedCellNumber().unwrap_or_else(|error| {
        error!("SegmentedControl.get_selectedCellNumber threw: {error:?}");
        0
    })
}

fn select_cell_with_number(control: &mut SegmentedControl, number: i32) {
    if let Err(error) = control.SelectCellWithNumber(number) {
        error!("SegmentedControl.SelectCellWithNumber threw: {error:?}");
    }
}

fn set_characteristic_labels(mut controller: Gc<BeatmapCharacteristicSegmentedControlController>, custom: &Level) {
    let Some(details) = custom.details.as_ref() else {
        return;
    };
    let Some(controller) = controller.as_mut() else {
        return;
    };

    let mut control = controller._segmentedControl;
    let Some(segmented) = control.as_mut() else {
        return;
    };

    let available: Vec<Characteristic> = list_elements(controller._currentlyAvailableBeatmapCharacteristics);
    let mut success = !available.is_empty();
    let selected = selected_cell_number(segmented);
    let mut cells = Vec::with_capacity(available.len());

    for characteristic in available {
        let Some(info) = characteristics::by_characteristic(characteristic) else {
            success = false;
            break;
        };

        info!("Setting custom label for characteristic: {}", info.serialized_name);

        let Some(characteristic_details) = details.characteristic(&info.serialized_name) else {
            success = false;
            break;
        };

        let label = characteristic_details
            .characteristic_label
            .as_deref()
            .unwrap_or(&characteristic_details.characteristic_name);
        let mut icon = info.icon();
        if let Some(file) = characteristic_details
            .characteristic_icon_image_file_name
            .as_deref()
            .filter(|file| !file.is_empty())
            && icons::is_initialized()
        {
            icon = icons::icon_for_path(&custom.path.join(file));
        }

        cells.push((icon, label.to_owned()));
    }

    if !success {
        return;
    }

    let items: Vec<Gc<IconSegmentedControl_DataItem>> = cells
        .into_iter()
        .filter_map(|(icon, label)| match IconSegmentedControl_DataItem::New(icon, util::string(&label), true) {
            Ok(item) => Some(item),
            Err(error) => {
                error!("IconSegmentedControl.DataItem threw: {error:?}");
                None
            }
        })
        .collect();

    if let Err(error) = segmented.SetData(Il2CppArray::new(items)) {
        error!("IconSegmentedControl.SetData threw: {error:?}");
        return;
    }
    select_cell_with_number(segmented, selected);
}

fn set_difficulty_labels(mut controller: Gc<BeatmapDifficultySegmentedControlController>, custom: &Level, key: &BeatmapKey) {
    let Some(details) = custom.details.as_ref() else {
        return;
    };
    let Some(controller) = controller.as_mut() else {
        return;
    };
    let Some(info) = characteristics::by_characteristic(key.characteristic) else {
        error!("Characteristic is not registered, cannot set custom difficulty labels");
        return;
    };
    let mut control = controller._difficultySegmentedControl;
    let Some(segmented) = control.as_mut() else {
        return;
    };

    let difficulties: Vec<Difficulty> = list_elements(controller._difficulties);
    let labels = match List_1::<Gc<Il2CppString>>::New_0() {
        Ok(labels) => labels,
        Err(error) => {
            error!("List<string> threw: {error:?}");
            return;
        }
    };

    let mut success = !difficulties.is_empty();
    let selected = selected_cell_number(segmented);

    for difficulty in difficulties {
        let Some(difficulty_details) = details.difficulty(&info.serialized_name, difficulty.0) else {
            success = false;
            break;
        };

        let label = match difficulty_details.custom_diff_label.as_deref() {
            Some(label) if !label.is_empty() => util::string(label),
            _ => difficulty_name(difficulty),
        };
        let mut list = labels;
        if let Some(list) = list.as_mut() {
            let _ = list.Add(label);
        }
    }

    if !success {
        return;
    }

    let texts: Gc<IReadOnlyList_1<Gc<Il2CppString>>> = util::cast(labels);
    if let Err(error) = segmented.SetTexts(texts, Gc::null()) {
        error!("TextSegmentedControl.SetTexts threw: {error:?}");
        return;
    }
    select_cell_with_number(segmented, selected);
}

/// `BeatmapDifficultyMethods.Name`.
fn difficulty_name(difficulty: Difficulty) -> Gc<Il2CppString> {
    util::call_static("", "BeatmapDifficultyMethods", "Name", (difficulty,)).unwrap_or_default()
}

#[hook("", "LevelListTableCell", "SetDataFromLevelAsync")]
fn set_data_from_level_async(
    this: &mut LevelListTableCell,
    level: Gc<BeatmapLevel>,
    is_favorite: bool,
    is_promoted: bool,
    is_updated: bool,
    interactable: bool,
) {
    set_data_from_level_async.original(this, level, is_favorite, is_promoted, is_updated, interactable);
    let Some(beatmap_level) = level.as_ref() else {
        return;
    };

    set_text(this._songBpmText, &(beatmap_level.beatsPerMinute as i32).to_string());
    let custom = songs::level_by_object(level).is_some();
    if let Some(text) = this._songAuthorText.as_mut()
        && let Err(error) = text.set_richText(true)
    {
        error!("Setting richText threw: {error:?}");
    }

    let mut authors = util::elements(beatmap_level.allLighters);
    authors.extend(util::elements(beatmap_level.allMappers));
    let mut authors: Vec<String> = authors.into_iter().map(util::read_or_empty).collect();
    authors.dedup();

    if !authors.is_empty() {
        let authors: Vec<String> = authors
            .iter()
            .map(|author| author.replace('<', "<\u{200B}").replace('>', "\u{200B}>"))
            .collect();
        let song_author_name = util::read_or_empty(beatmap_level.songAuthorName);
        let color = "ff69b4";
        set_text(
            this._songAuthorText,
            &format!(
                "<size=80%>{song_author_name}</size> <size=90%>[<color=#{color}>{}</color>]</size>",
                authors.join(", ")
            ),
        );
    }

    if let Some(text) = this._songNameText.as_mut()
        && let Ok(mut rect) = text.get_rectTransform()
        && let Some(rect) = rect.as_mut()
    {
        match rect.get_sizeDelta() {
            Ok(mut size) => {
                size.y = 6.5;
                if let Err(error) = rect.set_sizeDelta(size) {
                    error!("Setting sizeDelta threw: {error:?}");
                }
            }
            Err(error) => error!("Getting sizeDelta threw: {error:?}"),
        }
    }

    if is_favorite && let Some(badge) = this._favoritesBadgeImage.as_mut() {
        let color = if custom {
            Color { r: 1.0, g: 0.4, b: 0.7, a: 0.7 }
        } else {
            Color { r: 1.0, g: 1.0, b: 1.0, a: 1.0 }
        };
        if let Err(error) = badge.set_color(color) {
            error!("Setting the badge color threw: {error:?}");
        }
        if let Ok(mut transform) = badge.get_transform()
            && let Some(transform) = transform.as_mut()
            && let Err(error) = transform.set_localScale(Vector3 { x: 1.4, y: 1.4, z: 1.4 })
        {
            error!("Setting the badge scale threw: {error:?}");
        }
    }
}

fn set_text(mut text: Gc<TextMeshProUGUI>, value: &str) {
    if let Some(text) = text.as_mut()
        && let Err(error) = text.set_text(util::string(value))
    {
        error!("TMP_Text.set_text threw: {error:?}");
    }
}

// Custom packs have nothing to download.
#[hook("", "AnnotatedBeatmapLevelCollectionCell", "RefreshAvailabilityAsync")]
fn refresh_availability_async(this: &mut AnnotatedBeatmapLevelCollectionCell, entitlement_model: Gc<Il2CppObject>) {
    refresh_availability_async.original(this, entitlement_model);

    let custom = this
        ._beatmapLevelPack
        .as_ref()
        .and_then(|pack| pack.packID.as_ref())
        .is_some_and(|id| id.to_string_lossy().starts_with(CUSTOM_LEVEL_PACK_PREFIX));
    if custom && let Err(error) = this.SetDownloadIconVisible(false) {
        error!("SetDownloadIconVisible threw: {error:?}");
    }
}
