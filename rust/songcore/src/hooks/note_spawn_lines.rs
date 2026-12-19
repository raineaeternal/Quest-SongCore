//! `NoteSpawnLinesHooks.cpp`: hides the rotation spawn lines of a custom
//! level that asks for it.
//!
//! quest-hook cannot mark a hook final, so this one goes to flamingo directly.
//! This hook skips the original when a map hides its rotation spawn lines,
//! and an early return cuts off everything closer to the original than the
//! hook that returns. As a final hook, the closest to it, this one's early
//! return can only ever skip the game's own method, never another mod's hook
//! on it.

use std::ffi::c_void;
use std::sync::OnceLock;

use bs_cordl::GlobalNamespace::{BeatLineManager, NoteController};
use quest_hook::libil2cpp::{Gc, Il2CppClass};

use crate::overrides;

/// What flamingo calls: `BeatLineManager.HandleNoteWasSpawned`. A `Gc` is
/// a plain pointer, so this has the machine signature the game calls with.
type HandleNoteWasSpawned =
    unsafe extern "C" fn(this: Gc<BeatLineManager>, note: Gc<NoteController>);

/// Trampoline to the original method, set once at install.
static ORIGINAL: OnceLock<HandleNoteWasSpawned> = OnceLock::new();

pub fn install() {
    let method = Il2CppClass::find("", "BeatLineManager").and_then(|class| {
        class
            .find_method_callee::<&mut BeatLineManager, (Gc<NoteController>,), ()>(
                "HandleNoteWasSpawned",
            )
            .ok()
    });
    let hook = note_was_spawned as HandleNoteWasSpawned;
    let Some(original) = super::raw_hook("note_spawn_lines", method, hook as *mut c_void, true)
    else {
        return;
    };
    // SAFETY: the trampoline has the hooked method's signature.
    let original: HandleNoteWasSpawned = unsafe { std::mem::transmute(original) };
    let _ = ORIGINAL.set(original);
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
