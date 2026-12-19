//! Rust ports of SongCore's il2cpp-free logic.
//!
//! The C++ on `main` is the specification: every function here must return
//! exactly what it returns, quirks included.

pub mod audio;
pub mod cache;
pub mod collect;
pub mod config;
pub mod details;
#[cfg(feature = "parity")]
mod ffi;
pub mod hash;
pub mod text;
pub mod version;
