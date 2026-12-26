//! Puts custom levels' real mapper list, BPM and favorite tint in the song
//! list cells, which show the trimmed-down data the game was given.

use anyhow::Result;
use bs_cordl::GlobalNamespace::{BeatmapLevel, LevelListTableCell};
use bs_cordl::UnityEngine::{Color, Vector3};
use log::error;
use quest_hook::hook;
use quest_hook::libil2cpp::{Gc, Il2CppString};

use crate::CUSTOM_LEVEL_PREFIX;
use crate::hooks::custom_id;
use crate::utils::ExceptionText;

/// Pink, so that they stand out.
const CUSTOM_FAVORITE: Color = Color { r: 1.0, g: 0.4, b: 0.7, a: 0.7 };
const FAVORITE: Color = Color { r: 1.0, g: 1.0, b: 1.0, a: 1.0 };

pub fn install() {
    install!(set_data_from_level);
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
    if let Err(error) = show_level(this, level, is_favorite) {
        error!("Cannot show a level in the song list: {error:#}");
    }
}

fn show_level(this: &mut LevelListTableCell, level: &BeatmapLevel, is_favorite: bool) -> Result<()> {
    // As C#'s `Math.Round`, which PC SongCore uses.
    let bpm = level.beatsPerMinute.round_ties_even() as i32;
    let bpm = Il2CppString::new(bpm.to_string());
    this._songBpmText.set_text(bpm).exception_text()?;

    this._songAuthorText.set_richText(true).exception_text()?;
    if let Some(text) = authors_text(level) {
        this._songAuthorText.set_text(Il2CppString::new(text)).exception_text()?;
    }

    let mut name = this._songNameText.get_rectTransform().exception_text()?;
    let mut size = name.get_sizeDelta().exception_text()?;
    size.y = 6.5;
    name.set_sizeDelta(size).exception_text()?;

    if is_favorite {
        let is_custom = custom_id(level.levelID, CUSTOM_LEVEL_PREFIX);
        let color = if is_custom { CUSTOM_FAVORITE } else { FAVORITE };
        this._favoritesBadgeImage.set_color(color).exception_text()?;
        let mut badge = this._favoritesBadgeImage.get_transform().exception_text()?;
        badge.set_localScale(Vector3 { x: 1.4, y: 1.4, z: 1.4 }).exception_text()?;
    }
    Ok(())
}

/// The song's author, then the lighters and mappers, each once. `None` if it has neither of those.
fn authors_text(level: &BeatmapLevel) -> Option<String> {
    let mut names: Vec<String> = Vec::new();
    for list in [level.allLighters, level.allMappers] {
        let list = list.as_ref().map_or(&[][..], |list| list.as_slice());
        for name in list.iter().filter_map(|name| name.as_ref()) {
            // V4 maps have them for each difficulty.
            let name = name.to_string_lossy();
            if !names.contains(&name) {
                names.push(name);
            }
        }
    }
    if names.is_empty() {
        return None;
    }
    // Zero-width spaces, so that names are not read as rich text.
    let names: Vec<String> = names
        .iter()
        .map(|name| name.replace('<', "<\u{200B}").replace('>', "\u{200B}>"))
        .collect();
    let names = names.join(", ");
    let song_author = level.songAuthorName.as_ref().map(Il2CppString::to_string_lossy);
    let song_author = song_author.unwrap_or_default();
    Some(format!(
        "<size=80%>{song_author}</size> <size=90%>[<color=#ff69b4>{names}</color>]</size>"
    ))
}
