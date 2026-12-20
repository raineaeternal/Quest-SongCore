//! The self-contained hooks, one module per feature like `cpp/src/Hooks`.
//!
//! Every parameter and result uses its `bs_cordl` type, even when it is only
//! forwarded, so quest-hook's install-time check compares the whole signature
//! against the game's. SongCore's own classes are the exception: `bs_cordl`
//! has none, so those are looked up by name.
// Parameter counts come from the game's methods.
#![allow(clippy::too_many_arguments)]

use bs_cordl::System::Threading::Tasks::Task_1;
use log::error;
use quest_hook::libil2cpp::{Argument, Gc, Il2CppString, Returned, Type};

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

mod beatmap_version;
mod characteristics;
#[cfg(feature = "HMUI")]
mod custom_labels;
mod custom_levels_tab;
mod entitlements;
mod environment_names;
mod file_urls;
mod gameplay_colors;
#[cfg(feature = "Zenject")]
mod gameplay_installer;
#[cfg(feature = "BGLib+Polyglot")]
mod leaderboards;
#[cfg(feature = "BeatmapSaveDataVersion2_6_0AndEarlier")]
mod legacy_bpm_events;
mod level_bar;
mod level_filtering;
#[cfg(all(feature = "TMPro", feature = "UnityEngine+UI"))]
mod level_list_cells;
mod level_lookup;
mod level_packs;
mod movement;
mod note_spawn_lines;
mod obstacle_merging;
mod one_saber;
#[cfg(all(feature = "Analytics+Model", feature = "BeatGames+Analytics"))]
mod telemetry;
mod time_slice_processing;

pub fn install() {
    #[cfg(all(feature = "Analytics+Model", feature = "BeatGames+Analytics"))]
    telemetry::install();
    characteristics::install();
    obstacle_merging::install();
    level_bar::install();
    level_packs::install();
    #[cfg(feature = "BeatmapSaveDataVersion2_6_0AndEarlier")]
    legacy_bpm_events::install();
    one_saber::install();
    movement::install();
    note_spawn_lines::install();
    custom_levels_tab::install();
    entitlements::install();
    file_urls::install();
    level_lookup::install();
    level_filtering::install();
    #[cfg(all(feature = "TMPro", feature = "UnityEngine+UI"))]
    level_list_cells::install();
    #[cfg(feature = "BGLib+Polyglot")]
    leaderboards::install();
    environment_names::install();
    beatmap_version::install();
    #[cfg(feature = "Zenject")]
    gameplay_installer::install();
    #[cfg(feature = "HMUI")]
    custom_labels::install();
    gameplay_colors::install();
    time_slice_processing::install();
}
