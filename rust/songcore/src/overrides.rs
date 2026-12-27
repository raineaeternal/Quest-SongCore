//! What the level being played forces on the gameplay scene. The C++ Zenject
//! bindings `OneSaberOverride` and `RotationSpawnLinesOverride` read the
//! level's save data as the scene is set up and push what it asks for here,
//! which the hooks in `hooks` then read. `ffi` declares what C++ calls.

use std::sync::atomic::{AtomicU8, Ordering};

/// What the level sets the saber count to. Bit 0 is whether it says one at
/// all, bit 1 what it says.
static ONE_SABER: AtomicU8 = AtomicU8::new(0);
/// Whether the current level is custom and whether to show rotation spawn
/// lines, so that a custom level with nothing to show says so. Levels that are
/// not custom always show them, as in the base game.
static NOTE_SPAWN_LINES: AtomicU8 = AtomicU8::new(1 << 1);

/// The saber count the level forces, or `None` if it does not say.
pub fn one_saber() -> Option<bool> {
    let state = ONE_SABER.load(Ordering::Relaxed);
    (state & 1 != 0).then_some(state & 2 != 0)
}

/// Whether the current level is custom, and whether to show its rotation
/// spawn lines.
pub fn note_spawn_lines() -> (bool, bool) {
    let state = NOTE_SPAWN_LINES.load(Ordering::Relaxed);
    (state & 1 != 0, state & 2 != 0)
}

/// What `OneSaberOverride` found for the level being set up.
pub fn set_one_saber(active: bool, one_saber: bool) {
    ONE_SABER.store(active as u8 | (one_saber as u8) << 1, Ordering::Relaxed);
}

/// What `RotationSpawnLinesOverride` found for the level being set up.
pub fn set_note_spawn_lines(level_is_custom: bool, show_lines: bool) {
    NOTE_SPAWN_LINES.store(
        level_is_custom as u8 | (show_lines as u8) << 1,
        Ordering::Relaxed,
    );
}
