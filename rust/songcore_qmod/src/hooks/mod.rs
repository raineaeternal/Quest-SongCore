//! The self-contained hooks, one module per feature like `cpp/src/Hooks`.
//!
//! Every parameter and result uses its `bs_cordl` type, even when it is only
//! forwarded, so quest-hook's install-time check compares the whole signature
//! against the game's. SongCore's own classes are the exception: `bs_cordl`
//! has none, so those are looked up by name.
// Parameter counts come from the game's methods.
#![allow(clippy::too_many_arguments)]

/// Installs each named hook, logging what fails. The paths inside are fully
/// qualified so that each module only names what its hooks use.
macro_rules! install {
    ($($hook:ident),* $(,)?) => {$(
        // SAFETY: called once, from the mod's load, before the game runs the
        // hooked methods.
        match $hook.install() {
            Ok(_) => ::log::info!("Installed Rust hook {}", stringify!($hook)),
            Err(error) => ::log::error!(
                "Failed to install Rust hook {}: {error}",
                stringify!($hook)
            ),
        }
    )*};
}

mod legacy_bpm_events;
mod level_bar;
mod level_packs;
mod movement;
mod note_spawn_lines;
mod obstacle_merging;
mod one_saber;
mod telemetry;

pub fn install() {
    telemetry::install();
    obstacle_merging::install();
    level_bar::install();
    level_packs::install();
    legacy_bpm_events::install();
    one_saber::install();
    movement::install();
    note_spawn_lines::install();
}
