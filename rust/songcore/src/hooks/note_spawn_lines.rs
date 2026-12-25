//! Hides the rotation spawn lines of a custom level that asks for it.
//!
//! This skips the original, and a hook that does so also skips every hook closer
//! to the original. So it is `final`, the closest one, and can only skip the
//! game's own method.

use bs_cordl::GlobalNamespace::{BeatLineManager, NoteController};
use lapiz_rs::affinity_hook;
use lapiz_rs::zenject::DiContainer;
use quest_hook::libil2cpp::Gc;

use crate::overrides::RotationSpawnLinesOverride;

pub fn install(container: &mut DiContainer) {
    install_in!(container, note_was_spawned);
}

#[affinity_hook("", "BeatLineManager", "HandleNoteWasSpawned", final)]
#[inject(RotationSpawnLinesOverride)]
fn note_was_spawned(this: &mut BeatLineManager, note: Gc<NoteController>) {
    let level = note_was_spawned.injected();
    if !level.as_ref().is_some_and(RotationSpawnLinesOverride::hides) {
        note_was_spawned.original(this, note);
    }
}
