//! Finding, reading, checking, hashing, loading and keeping levels, without
//! il2cpp. `beatmap_models` reads the Info.dat. [`loader::LevelLoader`] loads [`Level`]s, and [`library::Library`]
//! keeps them.
//!
//! The C++ on `main` is the specification. Hashes and lengths must stay bit for
//! bit what it returned, quirks included: level IDs and cached song lengths
//! depend on them.

pub mod audio;
pub mod beatmap;
pub mod cache;
pub mod color;
pub mod config;
pub mod details;
pub mod hash;
pub mod info;
pub mod level;
pub mod library;
mod load;
pub mod loader;
pub mod refresh;
pub mod text;
pub mod version;

pub use load::Level;
