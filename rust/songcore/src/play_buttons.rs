//! Disables the play and practice buttons while the selected level cannot be played.

use std::sync::Arc;

use anyhow::Result;
use bs_cordl::GlobalNamespace::{StandardLevelDetailView, StandardLevelDetailViewController};
use bs_cordl::UnityEngine::UI::Button;
use log::error;
use quest_hook::libil2cpp::{
    Gc, GcTracked, Il2CppObject, NonNullGc, SafePtr, unsafe_impl_reference_type,
};

use crate::CUSTOM_LEVEL_PREFIX;
use crate::registry::capabilities::{CAPABILITIES, Capability};
use crate::registry::play_button::PLAY_BUTTON;
use crate::songs::{RuntimeSongLoader, SongLoader};
use crate::types::BeatmapKey;
use crate::utils::ExceptionText;

/// The C++ custom type that Zenject makes in the Menu container, as declared in
/// `cpp/include/UI/PlayButtonsUpdater.hpp`. Its methods call these.
#[repr(C)]
pub struct PlayButtonsUpdater {
    object: Il2CppObject,
    controller: Gc<StandardLevelDetailViewController>,
    /// The C++ `LevelSelect`, which only C++ uses.
    level_select: Gc<Il2CppObject>,
    loader: Gc<RuntimeSongLoader>,
    refresh_started: u64,
    refresh_ended: u64,
    disabling_mods_changed: u64,
    /// Whether the selected level or difficulty is a WIP one, which can only be practiced.
    is_wip: bool,
    /// Whether the selected difficulty requires a mod that is not there.
    misses_requirements: bool,
}
unsafe_impl_reference_type!(in quest_hook::libil2cpp for PlayButtonsUpdater.object => "SongCore::UI"."PlayButtonsUpdater");

// The C++ asserts the same.
const _: () = assert!(size_of::<PlayButtonsUpdater>() == 72);

impl PlayButtonsUpdater {
    /// Zenject's `Initialize`, on the main thread.
    pub fn initialize(mut this: NonNullGc<Self>) {
        let updater = SafePtr::new(this);
        if let Some(songs) = SongLoader::of(this.loader) {
            let on_started = updater.clone();
            this.refresh_started = songs.events.refresh_started.subscribe(move |()| on_started.update());
            let on_ended = updater.clone();
            this.refresh_ended = songs.events.refresh_ended.subscribe(move |_| on_ended.update());
            // Mods may do this on any thread, but the buttons need the main one.
            this.disabling_mods_changed = PLAY_BUTTON.changed.subscribe(move |_| {
                let updater = updater.clone();
                drop(songs.main.spawn(async move { updater.update() }));
            });
        }
        this.update();
    }

    /// Zenject's `Dispose`, on the main thread.
    pub fn dispose(&self) {
        if let Some(songs) = SongLoader::of(self.loader) {
            songs.events.refresh_started.unsubscribe(self.refresh_started);
            songs.events.refresh_ended.unsubscribe(self.refresh_ended);
        }
        PLAY_BUTTON.changed.unsubscribe(self.disabling_mods_changed);
    }

    /// The player selected the level and difficulty in `key`. Main thread.
    pub fn level_selected(&mut self, key: &BeatmapKey) {
        let songs = SongLoader::of(self.loader);
        self.is_wip = false;
        self.misses_requirements = false;
        let id = key.level_id();
        if id.starts_with(CUSTOM_LEVEL_PREFIX) {
            self.is_wip = id.ends_with(" WIP");
            self.read_details(songs, key);
        }
        self.update();
    }

    fn read_details(&mut self, songs: Option<Arc<SongLoader>>, key: &BeatmapKey) {
        let Some(difficulty) = songs.and_then(|songs| songs.difficulty(key)) else {
            return;
        };
        let Some(details) = difficulty.details() else {
            return;
        };
        for requirement in &details.requirements {
            if !CAPABILITIES.is_registered(&Capability::new(requirement.clone())) {
                self.misses_requirements = true;
            }
        }
        // A mapper can also mark a single difficulty as WIP.
        if details.warnings.iter().any(|warning| warning == "WIP") {
            self.is_wip = true;
        }
    }

    /// Main thread.
    fn update(&self) {
        // Unity may have destroyed the menu before Zenject disposes this.
        if !self.controller.is_awake() {
            return;
        }
        if let Some(view) = self.controller._standardLevelDetailView.as_nonnull()
            && let Err(error) = self.apply(view)
        {
            error!("Cannot update the play buttons: {error:#}");
        }
    }

    /// Enables or disables the buttons in `view`. Main thread.
    pub fn apply(&self, mut view: NonNullGc<StandardLevelDetailView>) -> Result<()> {
        if !view.is_awake() {
            return Ok(());
        }
        let can_start = self.can_start();
        let practice = view.get_practiceButton().exception_text()?;
        set_interactable(practice, can_start)?;
        let play = view.get_actionButton().exception_text()?;
        set_interactable(play, can_start && !self.is_wip)
    }

    fn can_start(&self) -> bool {
        let is_refreshing = SongLoader::of(self.loader).is_some_and(|songs| songs.is_refreshing());
        !is_refreshing && !self.misses_requirements && PLAY_BUTTON.disabling_mods().is_empty()
    }
}

fn set_interactable(mut button: Gc<Button>, interactable: bool) -> Result<()> {
    if button.is_awake() {
        button.set_interactable(interactable).exception_text()?;
    }
    Ok(())
}
