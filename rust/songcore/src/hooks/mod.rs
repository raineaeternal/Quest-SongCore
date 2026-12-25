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

/// Binds each named affinity hook into `$container`, logging what fails. Zenject
/// installs them before the scene's first `Start`, and uninstalls them when it
/// disposes the container.
macro_rules! install_in {
    ($container:expr, $($hook:ident),* $(,)?) => {$(
        if let Err(error) = $hook.install($container) {
            ::log::error!("Failed to bind Rust hook {}: {error}", stringify!($hook));
        }
    )*};
}

mod beatmap_version;
mod characteristics;
mod custom_labels;
mod custom_levels_tab;
mod entitlements;
mod environment_names;
mod file_urls;
mod gameplay_colors;
mod gameplay_installer;
mod leaderboards;
mod legacy_bpm_events;
mod level_bar;
mod level_filtering;
mod level_list_cells;
mod level_lookup;
mod level_packs;
mod levels_repository;
mod movement;
mod note_spawn_lines;
mod obstacle_merging;
mod one_saber;
mod reload_levels;
mod telemetry;
mod time_slice_processing;

use bs_cordl::System::Threading::Tasks::Task_1;
use lapiz_rs::zenject::DiContainer;
use log::error;
use quest_hook::libil2cpp::{Argument, Gc, Il2CppString, Returned, Type};

/// The hooks without state, for as long as the game's process runs.
pub fn install() {
    telemetry::install();
    characteristics::install();
    level_bar::install();
    level_packs::install();
    levels_repository::install();
    legacy_bpm_events::install();
    movement::install();
    custom_levels_tab::install();
    entitlements::install();
    file_urls::install();
    level_filtering::install();
    level_list_cells::install();
    leaderboards::install();
    environment_names::install();
    beatmap_version::install();
    gameplay_installer::install();
    time_slice_processing::install();
}

/// The hooks that inject the `RuntimeSongLoader`.
pub fn install_app(container: &mut DiContainer) {
    level_lookup::install(container);
    reload_levels::install(container);
    custom_labels::install(container);
    gameplay_colors::install(container);
}

/// The hooks that inject the services of the menu.
pub fn install_menu(container: &mut DiContainer) {
    obstacle_merging::install(container);
}

/// The hooks that inject the `overrides` of the level being played.
pub fn install_game_core(container: &mut DiContainer) {
    one_saber::install(container);
    note_spawn_lines::install(container);
}

/// Whether `id` is a game object id that carries `prefix`, which is how
/// custom levels and packs are told apart from store content.
pub(crate) fn custom_id(id: Gc<Il2CppString>, prefix: &str) -> bool {
    id.as_ref()
        .is_some_and(|id| id.to_string_lossy().starts_with(prefix))
}

/// A `Task_1` already completed with `value`, for hooks the C++ answered
/// with `Task.FromResult`. Hands back a null task, what the game is left
/// with anyway when the completion itself throws.
pub(crate) fn completed_task<T>(value: T) -> Gc<Task_1<T>>
where
    T: Type + Argument + Returned,
{
    fn complete<T>(value: T) -> quest_hook::libil2cpp::Result<Gc<Task_1<T>>>
    where
        T: Type + Argument + Returned,
    {
        let mut source = bs_cordl::System::Threading::Tasks::TaskCompletionSource_1::<T>::New_0()?;
        source.SetResult(value)?;
        source.get_Task()
    }

    complete(value).unwrap_or_else(|error| {
        error!("Could not complete a task: {error:?}");
        Gc::null()
    })
}
