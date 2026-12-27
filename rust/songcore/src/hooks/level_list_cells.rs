//! Puts custom levels' real mapper list, BPM and favorite tint in the song
//! list cells, which show the trimmed-down data the game was given.

use bs_cordl::GlobalNamespace::{BeatmapLevel, LevelListTableCell};
use bs_cordl::UnityEngine::{Color, Vector3};
use log::error;
use quest_hook::hook;
use quest_hook::libil2cpp::{Gc, Il2CppClass, Il2CppString};

pub fn install() {
    install!(set_data_from_level,);
}

/// Only the favorite badge distinguishes custom levels, so a class check
/// stands in for the cast.
fn is_custom_beatmap_level(level: &BeatmapLevel) -> bool {
    Il2CppClass::find("SongCore::SongLoader", "CustomBeatmapLevel")
        .is_some_and(|custom| custom.is_assignable_from(level.class()))
}

#[hook("", "LevelListTableCell", "SetDataFromLevelAsync")]
fn set_data_from_level(
    this: &mut LevelListTableCell,
    level: Gc<BeatmapLevel>,
    is_favorite: bool,
    is_promoted: bool,
    is_updated: bool,
    interactable: bool,
) {
    set_data_from_level.original(
        this,
        level,
        is_favorite,
        is_promoted,
        is_updated,
        interactable,
    );
    let Some(level) = level.as_ref() else {
        return;
    };

    if let Err(error) = this._songBpmText.set_text(Il2CppString::new(format!(
        "{}",
        level.beatsPerMinute as i32
    ))) {
        error!("Setting the BPM text threw: {error:?}");
    }

    let custom = is_custom_beatmap_level(level);
    if let Err(error) = this._songAuthorText.set_richText(true) {
        error!("Setting richText threw: {error:?}");
    }
    // Lighters then mappers, collapsing runs of equal names as the C++'s
    // std::unique did.
    let mut authors: Vec<String> = Vec::new();
    for list in [level.allLighters, level.allMappers] {
        if let Some(list) = list.as_ref() {
            authors.extend(
                list.as_slice()
                    .iter()
                    .filter_map(|author| author.as_ref())
                    .map(|author| author.to_string_lossy()),
            );
        }
    }
    authors.dedup();
    if !authors.is_empty() {
        let names: Vec<String> = authors
            .iter()
            .map(|author| author.replace('<', "<\u{200B}").replace('>', "\u{200B}>"))
            .collect();
        let song_author = level
            .songAuthorName
            .as_ref()
            .map(|author| author.to_string_lossy())
            .unwrap_or_default();
        let text = format!(
            "<size=80%>{song_author}</size> <size=90%>[<color=#ff69b4>{}]</color>]</size>",
            names.join(", ")
        );
        if let Err(error) = this._songAuthorText.set_text(Il2CppString::new(text)) {
            error!("Setting the author text threw: {error:?}");
        }
    }

    if let Ok(mut rect) = this._songNameText.get_rectTransform() {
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

    if is_favorite {
        let color = if custom {
            Color {
                r: 1.0,
                g: 0.4,
                b: 0.7,
                a: 0.7,
            }
        } else {
            Color {
                r: 1.0,
                g: 1.0,
                b: 1.0,
                a: 1.0,
            }
        };
        if let Err(error) = this._favoritesBadgeImage.set_color(color) {
            error!("Setting the badge color threw: {error:?}");
        }
        if let Ok(mut transform) = this._favoritesBadgeImage.get_transform() {
            let scale = Vector3 {
                x: 1.4,
                y: 1.4,
                z: 1.4,
            };
            if let Err(error) = transform.set_localScale(scale) {
                error!("Setting the badge scale threw: {error:?}");
            }
        }
    }
}
