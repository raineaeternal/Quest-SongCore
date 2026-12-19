//! `DeleteLevelButton.cpp`: a trash button left of the practice button that
//! deletes the selected custom level after a confirmation modal.

use std::sync::{Mutex, OnceLock};

use log::error;
use songcore_core::level_select::{self, LevelWasSelected};
use songcore_core::songs::{self, Completion, Level};
use songcore_core::assets;
use songcore_il2cpp::class::{Registration, invoke_void};
use songcore_il2cpp::{Object, bsml};

use crate::host::{self, HostMethod, HostSpec, TypeRef, VOID};
use crate::icons::{self, Icon};
use crate::progress;
use crate::unity::{self, Obj, Safe};

struct State {
    host: Safe,
    delete_button_root: Option<Safe>,
    last_selected_custom_level: Option<Level>,
    song_delete: Option<Completion>,
    subscription: u64,
}

static STATE: Mutex<Option<State>> = Mutex::new(None);
static REGISTRATION: OnceLock<Option<Registration>> = OnceLock::new();

static SPEC: HostSpec = HostSpec {
    name: c"DeleteLevelButton",
    fields: &[
        (c"_deleteButton", TypeRef::Named(c"UnityEngine.UI", c"Button")),
        (c"_deleteModal", TypeRef::Named(c"BSML", c"ModalView")),
        (c"_levelText", TypeRef::Named(c"TMPro", c"TextMeshProUGUI")),
    ],
    methods: &[
        HostMethod {
            name: c"AttemptDeleteCurrentlySelectedLevel",
            pointer: attempt_delete_currently_selected_level as *const _,
            invoker: invoke_void,
            params: &[],
            returns: VOID,
        },
        HostMethod {
            name: c"CommitDelete",
            pointer: commit_delete as *const _,
            invoker: invoke_void,
            params: &[],
            returns: VOID,
        },
    ],
};

fn host_object() -> Obj {
    STATE.lock().expect("the delete button lock is never poisoned").as_ref().map(|state| state.host.as_weak()).unwrap_or_default()
}

/// `controller` is the menu's `StandardLevelDetailViewController`.
pub fn initialize(controller: Obj) {
    let Some(host) = unity::safe(unity::obj(host::instantiate(&SPEC, &REGISTRATION))) else {
        error!("DeleteLevelButton could not start");
        return;
    };
    let subscription = level_select::LEVEL_WAS_SELECTED.subscribe(level_was_selected);
    *STATE.lock().expect("the delete button lock is never poisoned") = Some(State {
        host: host.clone(),
        delete_button_root: None,
        last_selected_custom_level: None,
        song_delete: None,
        subscription,
    });

    let host = host.as_weak();
    let detail_view = unity::get(controller, c"_standardLevelDetailView");
    let parent: Obj = unity::call(unity::transform(unity::get(detail_view, c"_practiceButton")), "get_parent", ())
        .unwrap_or_default();

    bsml::parse(
        "<icon-button id='_deleteButton' pref-width='10' pref-height='10' on-click='AttemptDeleteCurrentlySelectedLevel'/>",
        unity::handle(parent),
        unity::handle(host),
    );
    let delete_button_root = unity::game_object(unity::get(host, c"_deleteButton"));
    // The leftmost button.
    unity::call_void(unity::transform(delete_button_root), "SetAsFirstSibling", ());
    let button_image = unity::get_component(delete_button_root, c"BSML", c"ButtonIconImage");
    bsml::set_button_icon(unity::handle(button_image), unity::handle(icons::icon(Icon::Delete)));
    let image = unity::get(button_image, c"image");
    unity::call_void(
        unity::transform(image),
        "set_localScale",
        (bs_cordl::UnityEngine::Vector3 { x: 1.7, y: 1.7, z: 1.7 },),
    );
    let image_view = songcore_il2cpp::class(c"HMUI", c"ImageView");
    if unsafe { songcore_il2cpp::ffi::sc_is_instance(unity::handle(image), image_view) } {
        // SAFETY: `HMUI.ImageView._skew` is a float.
        if let Some(skew) = unsafe { songcore_il2cpp::field::<f32>(unity::handle(image), c"_skew") } {
            unsafe { *skew = 0.18 };
        }
    }

    bsml::parse(assets::DELETE_MODAL_BSML, unity::handle(parent), unity::handle(host));

    if let Some(state) = STATE.lock().expect("the delete button lock is never poisoned").as_mut() {
        state.delete_button_root = unity::safe(delete_button_root);
    }
}

pub fn dispose() {
    if let Some(state) = STATE.lock().expect("the delete button lock is never poisoned").take() {
        level_select::LEVEL_WAS_SELECTED.unsubscribe(state.subscription);
    }
}

/// Every menu frame: refreshes once a delete finishes.
pub fn tick() {
    let finished = {
        let mut state = STATE.lock().expect("the delete button lock is never poisoned");
        let Some(state) = state.as_mut() else {
            return;
        };
        let finished = state.song_delete.as_ref().is_some_and(Completion::is_done);
        if finished {
            state.song_delete = None;
        }
        finished
    };
    if finished {
        songs::refresh(false, Box::new(|| {}));
    }
}

fn update_button_state(state: &State) {
    let root = state.delete_button_root.as_ref().map(Safe::as_weak).unwrap_or_default();
    unity::set_active(root, state.last_selected_custom_level.is_some());
}

fn level_was_selected(selected: &LevelWasSelected) {
    if let Some(state) = STATE.lock().expect("the delete button lock is never poisoned").as_mut() {
        state.last_selected_custom_level = if selected.is_custom { selected.custom_level.clone() } else { None };
        update_button_state(state);
    }
}

extern "C" fn attempt_delete_currently_selected_level(_: Object) {
    let level = {
        let state = STATE.lock().expect("the delete button lock is never poisoned");
        let Some(state) = state.as_ref() else {
            return;
        };
        // Still waiting for a delete to finish.
        if state.song_delete.is_some() {
            return;
        }
        let Some(level) = state.last_selected_custom_level.clone() else {
            return;
        };
        level
    };
    let host = host_object();
    let song_name = level.level().as_ref().map(|level| level.songName).unwrap_or_default();
    unity::call_void(unity::get(host, c"_levelText"), "set_text", (song_name,));
    unity::call_void(unity::get(host, c"_deleteModal"), "Show", ());
}

extern "C" fn commit_delete(_: Object) {
    let level = STATE.lock().expect("the delete button lock is never poisoned").as_ref().and_then(|state| state.last_selected_custom_level.clone());
    if let Some(level) = level {
        let completion = Completion::default();
        songs::delete(level.path.clone(), completion.done());
        if let Some(state) = STATE.lock().expect("the delete button lock is never poisoned").as_mut() {
            state.song_delete = Some(completion);
        }
    }
    unity::call_void(unity::get(host_object(), c"_deleteModal"), "Hide", ());
    progress::show_message("Deleting level!", 5.0);
}
