//! What the menu and mods learn about the levels. All of it runs on the main thread.
//!
//! TODO: Decide whether to guarantee mods the main thread. Nothing checks it, and a callback of a
//! request made after the game ended already runs on the caller's thread. If so, add
//! `assert_main_thread` where these run. If not, take it out of the headers in `shared`.

use std::sync::Arc;

use song_load_rs::Refreshed;

use super::CustomLevel;
use crate::event::Event;

/// How a refresh or deletion ended. `songcore_result` in C.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(i32)]
pub enum Outcome {
    Done = 0,
    Failed = 1,
    /// The game ended first.
    Cancelled = 2,
}

/// The events of one run of the game, in its [`SongLoader`](super::SongLoader). The C ABI
/// has a set of its own that these are forwarded to, because mods subscribe before there
/// is a loader.
pub struct Events {
    /// Not for the refreshes of the timer, as `refresh_ended`.
    pub refresh_started: Event<()>,
    /// After `library_changed`, if that runs.
    pub refresh_ended: Event<Outcome>,
    /// The game has the new library already. Nothing is added or removed if only the
    /// level packs of mods changed, or if there are no levels.
    pub library_changed: Event<Refreshed<CustomLevel>>,
    /// Its files still exist.
    pub level_will_be_deleted: Event<Arc<CustomLevel>>,
}

impl Events {
    pub const fn new() -> Self {
        Events {
            refresh_started: Event::new(),
            refresh_ended: Event::new(),
            library_changed: Event::new(),
            level_will_be_deleted: Event::new(),
        }
    }

    /// Also runs the events of `other`, for as long as these exist.
    pub fn forward_to(&self, other: &'static Events) {
        self.refresh_started.subscribe(|args| other.refresh_started.invoke(args));
        self.refresh_ended.subscribe(|args| other.refresh_ended.invoke(args));
        self.library_changed.subscribe(|args| other.library_changed.invoke(args));
        self.level_will_be_deleted.subscribe(|args| other.level_will_be_deleted.invoke(args));
    }
}
