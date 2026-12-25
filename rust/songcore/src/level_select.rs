//! The successor of `LevelSelect.cpp`'s event half. The watcher class stays
//! C++ (it subscribes to the detail view's events with `custom-types`
//! delegates); it calls `songcore_rs_level_selected`, and the args are worked
//! out here, where the levels and their details live.

use std::sync::Arc;

use bs_cordl::GlobalNamespace::{BeatmapLevel, BeatmapLevelPack};
use log::warn;
use quest_hook::libil2cpp::{Gc, NonNullGc};
use song_load_rs::hash_from_level_id;

use crate::CUSTOM_LEVEL_PREFIX;
use crate::event::Event;
use crate::songs::{CustomLevel, RuntimeSongLoader, SongLoader};
use crate::types::BeatmapKey;

/// Static because only the C ABI uses it, and mods subscribe before the game starts.
pub static LEVEL_WAS_SELECTED: Event<LevelWasSelected> = Event::new();

/// What a mod's `songcore_on_level_was_selected` callback receives.
#[derive(Clone)]
pub struct LevelWasSelected {
    pub level_pack: Gc<BeatmapLevelPack>,
    pub beatmap_level: NonNullGc<BeatmapLevel>,
    pub beatmap_key: BeatmapKey,
    pub is_custom: bool,
    pub is_wip: bool,
    pub level_id: String,
    /// Empty when the level has no hash.
    pub hash: String,
    pub custom_level: Option<Arc<CustomLevel>>,
    /// The characteristic's serialized name, when the level's `Info.dat` has
    /// details for the selected difficulty. Otherwise `None`.
    pub characteristic_name: Option<String>,
}

/// `LevelSelect::StartLevelWasSelectedInvoke` and
/// `HandleCustomLevelWasSelected`, from what the C++ watcher can see.
///
/// # Safety
/// `key` points at the detail view's `BeatmapKey`, which lives past the call.
pub unsafe fn select(
    loader: Gc<RuntimeSongLoader>,
    level_pack: Gc<BeatmapLevelPack>,
    beatmap_level: Gc<BeatmapLevel>,
    key: *const BeatmapKey,
) {
    let Some(beatmap_level) = NonNullGc::new(beatmap_level) else {
        return;
    };
    // SAFETY: the caller vouches for `key`.
    let key = unsafe { *key };
    let level_id = key.level_id();
    let is_custom = level_id.starts_with(CUSTOM_LEVEL_PREFIX);

    let mut selected = LevelWasSelected {
        level_pack,
        beatmap_level,
        beatmap_key: key,
        is_custom,
        is_wip: false,
        level_id: level_id.clone(),
        hash: String::new(),
        custom_level: None,
        characteristic_name: None,
    };
    if is_custom && let Some(songs) = SongLoader::of(loader) {
        selected.is_wip = level_id.ends_with(" WIP");
        selected.hash = hash_from_level_id(&level_id).to_owned();
        selected.custom_level = songs.level_by_id(&level_id);
        // The C++ only named the characteristic when the Info.dat had details
        // for this difficulty; the same rule, from the parsed details.
        if let Some(name) = songs.characteristics.by_characteristic(key.characteristic)
            .map(|info| info.serialized_name)
            && selected
                .custom_level
                .as_ref()
                .is_some_and(|level| level.difficulty_details(&name, key.difficulty.0).is_some())
        {
            selected.characteristic_name = Some(name);
        }
    }
    if is_custom && selected.custom_level.is_none() {
        warn!("Level {level_id} was selected but is not loaded");
    }
    LEVEL_WAS_SELECTED.invoke(&selected);
}
