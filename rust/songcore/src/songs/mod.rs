//! The loaded levels: refreshing, deleting and finding them.
//!
//! `song_load_rs` does the work without the game. [`SongLoader`] runs it on the
//! game's threads, makes the game's objects from the levels, and tells the game,
//! the progress bar and the mods.
//!
//! Zenject makes a [`RuntimeSongLoader`] for each run of the game, which owns that
//! run's [`SongLoader`]. Hooks inject it. Mods call the C ABI in `api`, which uses
//! [`SongLoader::current`].
//!
//! The events are statics, because mods subscribe before the game starts.

mod completion;
mod delete;
mod events;
mod level;
mod loader;
mod packs;
mod refresh;

pub use completion::Completion;
pub use events::{
    CUSTOM_LEVEL_PACKS_REFRESHED, CUSTOM_LEVEL_PACKS_WILL_REFRESH, Repository, SONG_DELETED,
    SONG_WILL_BE_DELETED, SONGS_LOADED, SONGS_WILL_REFRESH,
};
pub use level::CustomLevel;
pub use loader::{RuntimeSongLoader, SongLoader};
pub use packs::Packs;
