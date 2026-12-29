//! Puts custom levels' real mapper list, BPM and favorite tint in the song
//! list cells, which show the trimmed-down data the game was given.

use anyhow::Result;
use bs_cordl::GlobalNamespace::{BeatmapLevel, LevelListTableCell};
use bs_cordl::UnityEngine::{Color, Vector3};
use log::error;
use quest_hook::hook;
use quest_hook::libil2cpp::{Gc, Il2CppString};

use crate::beatmap::GameLevel;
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
    let level = GameLevel::of(level);
    let Some(level) = level.as_ref() else {
        return;
    };
    if let Err(error) = show_level(this, level, is_favorite) {
        error!("Cannot show a level in the song list: {error:#}");
    }
}

fn show_level(this: &mut LevelListTableCell, level: &GameLevel, is_favorite: bool) -> Result<()> {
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
        let color = if level.is_custom() { CUSTOM_FAVORITE } else { FAVORITE };
        this._favoritesBadgeImage.set_color(color).exception_text()?;
        let mut badge = this._favoritesBadgeImage.get_transform().exception_text()?;
        badge.set_localScale(Vector3 { x: 1.4, y: 1.4, z: 1.4 }).exception_text()?;
    }
    Ok(())
}

/// The song's author, then the lighters and mappers, each once. `None` if it has neither of those.
fn authors_text(level: &GameLevel) -> Option<String> {
    let names = level.lighters_and_mappers();
    if names.is_empty() {
        return None;
    }
    // Zero-width spaces, so that names are not read as rich text.
    let names: Vec<String> = names
        .iter()
        .map(|name| name.replace('<', "<\u{200B}").replace('>', "\u{200B}>"))
        .collect();
    let names = names.join(", ");
    let song_author = level.song_author();
    Some(format!(
        "<size=80%>{song_author}</size> <size=90%>[<color=#ff69b4>{names}</color>]</size>"
    ))
}
