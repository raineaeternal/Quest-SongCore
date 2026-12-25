//! The loaded levels: refreshing, deleting and finding them.
//!
//! `song_load_rs` does the work. [`SongLoader`] runs it on the game's threads and
//! tells the game, the progress bar and the mods.
//!
//! Zenject makes a [`RuntimeSongLoader`] for each run of the game, which owns that
//! run's [`SongLoader`]. Hooks inject it. Mods call the C ABI in `api`, which uses
//! the [`current`] one.
//!
//! The events are statics, because mods subscribe before the game starts.

use std::sync::Arc;

use bs_cordl::GlobalNamespace::BeatmapLevel;
use quest_hook::libil2cpp::SafePtr;
use song_load_rs::details::{DifficultyDetails, LevelDetails, SaveDataVersion};
use song_load_rs::library::hash_from_level_id;

mod completion;
mod delete;
mod events;
mod library;
mod loader;
mod packs;
mod refresh;

pub use completion::Completion;
pub use events::{
    CUSTOM_LEVEL_PACKS_REFRESHED, CUSTOM_LEVEL_PACKS_WILL_REFRESH, Repository, SONG_DELETED,
    SONG_WILL_BE_DELETED, SONGS_LOADED, SONGS_WILL_REFRESH,
};
pub use loader::{RuntimeSongLoader, SongLoader, current, of};
pub use packs::Packs;

/// The game's object of a loaded level, and the `Info.dat` it was made from.
pub struct Loaded {
    /// A `CustomBeatmapLevel`. The GC does not see Rust's heap, so keep objects
    /// only in a `SafePtr`.
    pub object: SafePtr<BeatmapLevel>,
    /// The text of the `Info.dat`.
    pub info: Arc<str>,
    pub version: SaveDataVersion,
    /// The custom data of the `Info.dat`, if it is well formed.
    pub details: Option<LevelDetails>,
}
pub type LevelObject = Arc<Loaded>;
pub type Level = song_load_rs::library::Level<LevelObject>;
/// A level and the path it was loaded from.
pub type Located = song_load_rs::loader::Located<LevelObject>;

/// The hash in a level's ID, empty for a level without one.
pub fn hash(level: &Level) -> &str {
    hash_from_level_id(&level.id)
}

/// The `Info.dat` custom data for one characteristic and difficulty.
pub fn difficulty_details<'a>(
    level: &'a Level,
    characteristic_name: &str,
    difficulty: i32,
) -> Option<&'a DifficultyDetails> {
    level
        .object
        .details
        .as_ref()?
        .difficulty(characteristic_name, difficulty)
}
