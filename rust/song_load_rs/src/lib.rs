//! Rust ports of SongCore's il2cpp-free logic.
//!
//! The C++ implementations in `cpp/src/Utils` are the specification: every function
//! here must return exactly what they return, quirks included.

pub mod audio;
mod ffi;
pub mod hash;
