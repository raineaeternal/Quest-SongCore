//! Finding, reading, checking, hashing, loading and keeping levels, without il2cpp.
//! `README.md` has an overview with examples.
//!
//! - [`LevelLoader`] compares the disk with a [`Library`], and makes a new one with the
//!   [`Level`]s that changed. A [`Scope`] says where it looks.
//! - [`BeatmapSource`] reads the files of one level, and [`Level::load`] all that they say.
//!
//! Hashes and lengths must stay bit for bit what they are, quirks included: level IDs
//! depend on them.

mod audio;
mod beatmap;
pub mod cache;
mod color;
mod details;
mod hash;
pub mod info;
mod level;
mod library;
mod loader;
mod open_folder;
mod parallel;
mod progress;
mod refresh;
mod scan;
mod scope;
mod selection;
pub mod text;

pub use beatmap::{BeatmapFile, BeatmapSource, delete_level};
pub use color::Color;
pub use details::{CharacteristicDetails, LevelDetails};
pub use level::Level;
pub use library::{Library, hash_from_level_id};
pub use loader::LevelLoader;
pub use progress::LevelProgress;
pub use refresh::Refreshed;
pub use scan::{FoundLevel, Root};
pub use scope::Scope;
pub use selection::index_to_select;

/// Compiles the examples in the README.
#[cfg(doctest)]
#[doc = include_str!("../README.md")]
struct Readme;
