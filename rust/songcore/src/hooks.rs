//! The self-contained hooks, one module per feature like `src/Hooks` on `main`.
//!
//! Every parameter and result uses its `bs_cordl` type, even when it is only
//! forwarded, so quest-hook's install-time check compares the whole signature
//! against the game's. SongCore's own classes are the exception: `bs_cordl`
//! has none, so those are looked up by name.
// Parameter counts come from the game's methods.
#![allow(clippy::too_many_arguments)]

use std::ffi::c_void;

use bs_cordl::System::Threading::Tasks::Task_1;
use flamingo_rs::{HookBuilder, HookName, Instruction};
use log::{error, info};
use quest_hook::libil2cpp::{Argument, Gc, Il2CppString, MethodInfo, Returned, Type, WrapRaw};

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

/// Hooks `method` through flamingo directly, for methods `#[hook]` cannot
/// name. Returns the trampoline to the original.
pub(crate) fn raw_hook(
    name: &str,
    method: Option<&'static MethodInfo>,
    replacement: *mut c_void,
) -> Option<*mut c_void> {
    let Some(target) = method.and_then(|method| method.raw().methodPointer) else {
        error!("Failed to find the method for Rust hook {name}");
        return None;
    };
    let hook_name = HookName::namespaced("songcore", name).ok()?;
    // SAFETY: callers pass a replacement with the method's signature.
    let installed = unsafe {
        HookBuilder::new()
            .name(hook_name)
            .install(target as *mut Instruction, replacement)
    };
    match installed {
        Ok(hook) => {
            let original = hook.original().map(|trampoline| trampoline.cast_mut().cast());
            // Dropping the handle would uninstall the hook.
            std::mem::forget(hook);
            info!("Installed Rust hook {name}");
            original
        }
        Err(error) => {
            error!("Failed to install Rust hook {name}: {error}");
            None
        }
    }
}

mod beatmap_version;
mod characteristics;
mod clamp_patches;
mod color_overrides;
mod custom_level_packs;
mod custom_levels_tab;
mod entitlements;
mod environment_names;
mod file_urls;
mod gameplay_installer;
mod leaderboards;
mod legacy_bpm_events;
mod level_audio;
mod level_bar;
mod level_filtering;
mod level_list_cells;
mod level_lookup;
mod level_packs;
mod movement;
mod note_spawn_lines;
mod obstacle_merging;
mod one_saber;
mod song_details;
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
    custom_levels_tab::install();
    entitlements::install();
    file_urls::install();
    level_lookup::install();
    level_filtering::install();
    level_list_cells::install();
    leaderboards::install();
    environment_names::install();
    beatmap_version::install();
    gameplay_installer::install();
    characteristics::install();
    clamp_patches::install();
    color_overrides::install();
    custom_level_packs::install();
    level_audio::install();
    song_details::install();
}
