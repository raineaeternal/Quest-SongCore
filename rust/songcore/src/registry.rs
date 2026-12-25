//! The registries: capabilities, play button disabling, level packs and custom
//! characteristics. The C++ `SongCore.cpp` held these for the C++ API; Rust
//! owns them now, and `api` exposes them through the C ABI.

/// What the game is capable of with the installed mods, for map requirements.
pub mod capabilities;
/// The custom characteristics of mods.
pub mod characteristics;
/// The level packs of mods.
pub mod level_packs;
/// Which mods keep the play button disabled.
pub mod play_button;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[repr(i32)]
pub enum EventKind {
    Registered = 0,
    Unregistered = 1,
}
