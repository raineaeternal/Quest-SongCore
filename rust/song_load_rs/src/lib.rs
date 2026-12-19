//! SongCore's il2cpp-free logic.
//!
//! Hashes and lengths must stay bit for bit what the original C++ returned,
//! quirks included: level IDs and cached song lengths depend on them.

pub mod audio;
pub mod beatmap;
pub mod cache;
pub mod color;
pub mod hash;
pub mod level;
pub mod library;
pub mod refresh;
mod utils;
