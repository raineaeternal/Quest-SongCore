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
//! The loader has the [`Events`] too. Only the subscriptions of mods are static, in
//! `api`, because mods subscribe before the game starts.

mod audio;
mod events;
mod game;
mod level;
mod loader;
mod packs;
mod refresh;

pub use audio::{SongAudio, SongTask};
pub use events::{Events, Outcome};
pub use level::{CustomDifficulty, CustomLevel};
pub use loader::{RuntimeSongLoader, SongLoader};
pub use refresh::OnDone;
