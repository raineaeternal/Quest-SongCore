//! Finding, reading, checking, hashing, loading and keeping levels, without
//! il2cpp. `beatmap_models` reads the Info.dat. [`refresh::LevelLoader`] compares the
//! disk with a [`library::Library`], and makes a new one with the [`Level`]s that
//! changed.
//!
//! Hashes and lengths must stay bit for bit what they are, quirks included: level IDs
//! depend on them.

pub mod audio;
pub mod beatmap;
pub mod cache;
pub mod color;
pub mod details;
pub mod disk;
pub mod hash;
pub mod info;
pub mod level;
pub mod library;
pub mod queue;
pub mod refresh;
pub mod scan;
pub mod text;
pub mod version;

pub use level::Level;
