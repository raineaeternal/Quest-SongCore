//! `libsongcore.so`: the C++ in `cpp`, compiled by `build.rs`, around the
//! Rust core in `songcore`. This crate owns what the outside world touches:
//! the modloader's entry points in `startup`, the C ABI for mods in `api`,
//! declared by the headers in `shared`, and the `songcore_rs_*` functions the
//! C++ calls, declared in `cpp/include/songcore_rs.h` and in `ffi`.

pub mod api;
mod ffi;
mod requirements;
mod startup;
