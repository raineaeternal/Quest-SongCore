//! `PlayButtonsUpdater.cpp`: the play and practice buttons stay off while
//! songs refresh, while a mod disables them, or while the selected custom
//! level needs a missing capability. WIP levels allow practice only.

use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

use songcore_core::level_select::{self, LevelWasSelected};
use songcore_core::{registry, songs};

use crate::unity::{self, Obj};

/// Read by the `StandardLevelDetailView.ShowContent` hook.
pub static IS_PRACTICE_BUTTON_INTERACTABLE: AtomicBool = AtomicBool::new(true);
pub static IS_PLAY_BUTTON_INTERACTABLE: AtomicBool = AtomicBool::new(true);

#[derive(Default)]
struct State {
    play_button: Option<unity::Safe>,
    practice_button: Option<unity::Safe>,
    any_disabling_mods: bool,
    is_refreshing: bool,
    level_is_custom: bool,
    level_is_wip: bool,
    missing_requirements: bool,
    subscriptions: [u64; 4],
}

static STATE: Mutex<Option<State>> = Mutex::new(None);

impl State {
    fn is_player_allowed_to_start(&self) -> bool {
        !self.is_refreshing && !self.any_disabling_mods && !(self.level_is_custom && self.missing_requirements)
    }

    fn update_play_buttons_state(&self) {
        let interactable = self.is_player_allowed_to_start();
        let play = interactable && !self.level_is_wip;
        IS_PRACTICE_BUTTON_INTERACTABLE.store(interactable, Ordering::Relaxed);
        IS_PLAY_BUTTON_INTERACTABLE.store(play, Ordering::Relaxed);
        let (practice_button, play_button) = (self.practice_button.clone(), self.play_button.clone());
        songcore_il2cpp::main_thread::schedule(move || {
            set_interactable(unity::weak(&practice_button), interactable);
            set_interactable(unity::weak(&play_button), play);
        });
    }
}

fn set_interactable(button: Obj, interactable: bool) {
    if unity::alive(button) {
        unity::call_void(button, "set_interactable", (interactable,));
    }
}

fn update(change: impl FnOnce(&mut State)) {
    if let Some(state) = STATE.lock().expect("the play buttons lock is never poisoned").as_mut() {
        change(state);
        state.update_play_buttons_state();
    }
}

fn level_was_selected(selected: &LevelWasSelected) {
    let missing_requirements = selected.difficulty_details().is_some_and(|details| {
        details
            .requirements
            .iter()
            .any(|requirement| !registry::is_capability_registered(requirement))
    });
    update(|state| {
        state.level_is_custom = selected.is_custom;
        state.level_is_wip = selected.is_wip;
        state.missing_requirements = missing_requirements;
    });
}

/// `controller` is the menu's `StandardLevelDetailViewController`.
pub fn initialize(controller: Obj) {
    let view = unity::get(controller, c"_standardLevelDetailView");
    let mut state = State {
        play_button: unity::safe(unity::get(view, c"_actionButton")),
        practice_button: unity::safe(unity::get(view, c"_practiceButton")),
        any_disabling_mods: !registry::disabling_mods().is_empty(),
        is_refreshing: songs::are_songs_refreshing(),
        ..State::default()
    };
    state.subscriptions = [
        songs::SONGS_WILL_REFRESH.subscribe(|_| update(|state| state.is_refreshing = true)),
        songs::SONGS_LOADED.subscribe(|_| update(|state| state.is_refreshing = false)),
        registry::PLAY_BUTTON_DISABLING_MODS_CHANGED
            .subscribe(|mods| update(|state| state.any_disabling_mods = !mods.is_empty())),
        level_select::LEVEL_WAS_SELECTED.subscribe(level_was_selected),
    ];
    *STATE.lock().expect("the play buttons lock is never poisoned") = Some(state);
    update(|_| {});
}

pub fn dispose() {
    let Some(state) = STATE.lock().expect("the play buttons lock is never poisoned").take() else {
        return;
    };
    let [will_refresh, loaded, disabling, selected] = state.subscriptions;
    songs::SONGS_WILL_REFRESH.unsubscribe(will_refresh);
    songs::SONGS_LOADED.unsubscribe(loaded);
    registry::PLAY_BUTTON_DISABLING_MODS_CHANGED.unsubscribe(disabling);
    level_select::LEVEL_WAS_SELECTED.unsubscribe(selected);
    IS_PRACTICE_BUTTON_INTERACTABLE.store(true, Ordering::Relaxed);
    IS_PLAY_BUTTON_INTERACTABLE.store(true, Ordering::Relaxed);
}
