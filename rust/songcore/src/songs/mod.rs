//! The loaded levels: refreshing, deleting and finding them. Rust code calls
//! these directly. Mods call the C ABI in `api`, which runs these events.
//!
//! The list in [`library`] is the only one that counts. `RuntimeSongLoader` in
//! C++ runs the game-visible events and has the level packs, which changing
//! does nothing here.

use std::path::PathBuf;
use std::sync::Arc;

use bs_cordl::GlobalNamespace::BeatmapLevel;
use quest_hook::libil2cpp::SafePtr;
use song_load_rs::details::{DifficultyDetails, LevelDetails, SaveDataVersion};
use song_load_rs::library::hash_from_level_id;

mod completion;
mod delete;
mod events;
mod host;
mod library;
mod refresh;

pub use completion::{Completion, Done};
pub use delete::{delete_level, delete_level_on_last_host};
pub use events::{
    CUSTOM_LEVEL_PACKS_REFRESHED, CUSTOM_LEVEL_PACKS_WILL_REFRESH, Repository, SONG_DELETED,
    SONG_WILL_BE_DELETED, SONGS_LOADED, SONGS_WILL_REFRESH, packs_refreshed, packs_will_refresh,
};
pub use host::{Host, RuntimeSongLoader, read_owner, update_level_packs};
pub use library::{
    delete_levels_from_memory, read_level_by_hash, read_level_by_id, read_level_by_path,
    read_levels,
};
pub use refresh::{are_songs_refreshing, update_levels, update_levels_on_last_host};

/// The game object of a loaded level, and what the C ABI reads from it. The
/// GC does not see Rust's heap, so keep objects only in a `SafePtr`.
pub struct Loaded {
    /// A `CustomBeatmapLevel`.
    pub object: SafePtr<BeatmapLevel>,
    /// The text of the level's `Info.dat`.
    pub info: Arc<str>,
    pub version: SaveDataVersion,
    /// The custom data of the `Info.dat`, if it parsed.
    pub details: Option<LevelDetails>,
}

pub type LevelObject = Arc<Loaded>;
pub type Level = song_load_rs::library::Level<LevelObject>;
/// A level and the path it was loaded from.
pub type Located = (PathBuf, Level);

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
