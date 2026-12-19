//! SongCore's il2cpp-free logic.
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
#[cfg(feature = "parity")]
mod ffi;
pub mod hash;
pub mod level;
pub mod library;
pub mod refresh;
pub mod text;
mod utils;
pub mod version;
