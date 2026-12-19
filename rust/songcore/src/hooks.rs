//! The hooks, one module per feature like `src/Hooks` on `main`.
//!
//! Every parameter and result uses its `bs_cordl` type, even when it is only
//! forwarded, so quest-hook's install-time check compares the whole signature
//! against the game's. SongCore's own classes are the exception: `bs_cordl`
//! has none, so those are looked up by name.
// Parameter counts come from the game's methods.
#![allow(clippy::too_many_arguments)]

use std::ffi::c_void;

use flamingo_rs::{HookBuilder, HookName, Instruction};
use log::{error, info};
use quest_hook::libil2cpp::{Gc, Il2CppString, MethodInfo, WrapRaw};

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

mod characteristics;
pub mod gameplay;
mod legacy_bpm_events;
mod level_bar;
mod loading;
mod note_spawn_lines;
mod obstacle_merging;
mod telemetry;
mod ui;

pub fn install() {
    characteristics::install();
    gameplay::install();
    loading::install();
    ui::install();
    telemetry::install();
    obstacle_merging::install();
    level_bar::install();
    legacy_bpm_events::install();
    note_spawn_lines::install();
}

/// Whether `id` is a game object id that carries `prefix`, which is how
/// custom levels and packs are told apart from store content.
pub(crate) fn custom_id(id: Gc<Il2CppString>, prefix: &str) -> bool {
    id.as_ref()
        .is_some_and(|id| id.to_string_lossy().starts_with(prefix))
}

/// Hooks `method` through flamingo directly, for methods `#[hook]` cannot
/// name or hooks that must be final. Returns the trampoline to the original.
pub(crate) fn raw_hook(
    name: &str,
    method: Option<&'static MethodInfo>,
    replacement: *mut c_void,
    final_hook: bool,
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
            .final_hook(final_hook)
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
