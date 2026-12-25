//! Finding, checking, hashing, loading and keeping levels, without il2cpp.
//! [`loader`] is the async entry point. [`load::load`] returns what a level's
//! files say, for the caller to make the game's object from.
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
pub mod level;
pub mod library;
pub mod load;
pub mod loader;
pub mod refresh;
pub mod text;
pub mod version;
