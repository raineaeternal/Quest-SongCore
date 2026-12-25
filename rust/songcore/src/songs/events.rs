//! What the C ABI tells mods about the levels and the level packs.

use std::sync::Arc;

use bs_cordl::GlobalNamespace::BeatmapLevelsRepository;
use quest_hook::libil2cpp::Gc;

use super::CustomLevel;
use crate::event::Event;

/// The `CustomBeatmapLevelsRepository` in [`super::Packs`], where mods add their
/// packs.
#[derive(Clone, Copy)]
pub struct Repository(pub Gc<BeatmapLevelsRepository>);

// These run on the main thread.

pub static SONGS_WILL_REFRESH: Event<()> = Event::new();
/// After the level packs are refreshed, so the game already has the levels.
pub static SONGS_LOADED: Event<Vec<Arc<CustomLevel>>> = Event::new();
pub static CUSTOM_LEVEL_PACKS_WILL_REFRESH: Event<Repository> = Event::new();
pub static CUSTOM_LEVEL_PACKS_REFRESHED: Event<Repository> = Event::new();
pub static SONG_WILL_BE_DELETED: Event<Arc<CustomLevel>> = Event::new();
pub static SONG_DELETED: Event<()> = Event::new();
