//! Hides the rotation spawn lines of a custom level that asks for it.
//!
//! quest-hook cannot mark a hook final, so this one goes to flamingo directly.
//! Final makes it run after other mods' hooks.
//!
//! This hook skips the original when a map hides its rotation spawn lines,
//! and an early return cuts off everything closer to the original than the
//! hook that returns. As a final hook, the closest to it, this one's early
//! return can therefore only ever skip the game's own method, never another
//! mod's hook on it. flamingo calls this placement `final`, and exposes it
//! as `HookBuilder::final_hook`. quest-hook has no equivalent: its `before`
//! and `after` order a hook against named ones already installed, not
//! against every hook, including ones installed later.

use std::ffi::c_void;
use std::sync::OnceLock;

use bs_cordl::GlobalNamespace::{BeatLineManager, NoteController};
use flamingo_rs::{HookBuilder, HookName, Instruction};
use log::{error, info};
use quest_hook::libil2cpp::{Gc, Type, WrapRaw};

use crate::overrides;

/// What flamingo calls: `BeatLineManager.HandleNoteWasSpawned`. A `Gc` is
/// a plain pointer, so this has the machine signature the game calls with.
/// The original is unsafe to call, as quest-hook treats every original.
type HandleNoteWasSpawned =
    unsafe extern "C" fn(this: Gc<BeatLineManager>, note: Gc<NoteController>);

/// Trampoline to the original method, set once at install.
static ORIGINAL: OnceLock<HandleNoteWasSpawned> = OnceLock::new();

pub fn install() {
    // TODO: `Type::class()` panics if the class is ever missing, while the
    // #[hook] installs only log. Decide later whether this one should too.
    let Some(target) = BeatLineManager::class()
        .find_method_callee::<&mut BeatLineManager, (Gc<NoteController>,), ()>(
            "HandleNoteWasSpawned",
        )
        .ok()
        .and_then(|method| method.raw().methodPointer)
    else {
        error!("Failed to find BeatLineManager.HandleNoteWasSpawned");
        return;
    };
    let Ok(name) = HookName::namespaced("songcore", "note_spawn_lines") else {
        return;
    };
    let hook = note_was_spawned as HandleNoteWasSpawned;
    // SAFETY: the signature was checked against the method above.
    let installed = unsafe {
        HookBuilder::new()
            .name(name)
            .final_hook(true)
            .install(target as *mut Instruction, hook as *mut c_void)
    };
    match installed {
        Ok(installed) => {
            if let Some(original) = installed.original() {
                // SAFETY: the trampoline has the hooked method's signature.
                let original: HandleNoteWasSpawned = unsafe { std::mem::transmute(original) };
                let _ = ORIGINAL.set(original);
            }
            // Dropping the handle would uninstall the hook.
            std::mem::forget(installed);
            info!("Installed Rust hook note_spawn_lines");
        }
        Err(error) => error!("Failed to install Rust hook note_spawn_lines: {error}"),
    }
}

extern "C" fn note_was_spawned(this: Gc<BeatLineManager>, note: Gc<NoteController>) {
    let (custom, show) = overrides::note_spawn_lines();
    if custom && !show {
        return;
    }
    if let Some(original) = ORIGINAL.get() {
        // SAFETY: the trampoline has the hooked method's signature, and the
        // game would have run the original itself had we not hooked it.
        unsafe { original(this, note) };
    }
}
