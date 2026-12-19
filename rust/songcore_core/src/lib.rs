//! SongCore's state and logic: the config and cache, the registries, the
//! level loader and the runtime song loader. `songcore` wires it into the
//! game and exports the C ABI; `songcore_ui` builds the UI on it.

pub mod assets;
pub mod characteristics;
pub mod event;
pub mod level_select;
pub mod loader;
pub mod registry;
pub mod repository;
pub mod songs;
pub mod state;
pub mod types;
pub mod util;

pub const CUSTOM_LEVEL_PREFIX: &str = "custom_level_";
pub const CUSTOM_LEVEL_PACK_PREFIX: &str = "custom_levelPack_";
