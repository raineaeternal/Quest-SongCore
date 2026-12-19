//! `ColorsOptions.cpp`: the modal that previews a level's custom colors and
//! toggles which of them SongCore applies.

use std::sync::{Mutex, OnceLock};

use bs_cordl::GlobalNamespace::ColorSchemeView;
use bs_cordl::UnityEngine::{Color, Object as UnityObject, Resources, Transform};
use log::error;

use song_load_rs::details::{self, CustomColors};
use songcore_core::assets;
use songcore_core::state::update_config;
use songcore_core::util;
use songcore_il2cpp::class::{Registration, invoke_bool, invoke_void_bool};
use songcore_il2cpp::{Object, bsml, delegate};

use crate::host::{self, BOOLEAN, HostMethod, HostSpec, TypeRef, VOID};
use crate::unity::{self, Obj};

const VOID_COLOR: details::Color = details::Color { r: 0.5, g: 0.5, b: 0.5, a: 0.25 };

#[derive(Default)]
struct State {
    controller: Option<unity::Safe>,
    host: Option<unity::Safe>,
    color_scheme_view: Option<unity::Safe>,
    modal_hide_action: Option<unity::Safe>,
    modal_position: Option<[f32; 3]>,
}

static STATE: Mutex<Option<State>> = Mutex::new(None);
static ON_MODAL_HIDE: Mutex<Option<fn()>> = Mutex::new(None);
static REGISTRATION: OnceLock<Option<Registration>> = OnceLock::new();

macro_rules! toggle {
    ($get:ident, $set:ident, $field:ident) => {
        extern "C" fn $get(_: Object) -> bool {
            songcore_core::state::config().$field
        }
        extern "C" fn $set(_: Object, value: bool) {
            update_config(|config| {
                config.$field = value;
                true
            });
        }
    };
}

toggle!(get_note_colors, set_note_colors, custom_song_note_colors);
toggle!(get_obstacle_colors, set_obstacle_colors, custom_song_obstacle_colors);
toggle!(get_environment_colors, set_environment_colors, custom_song_environment_colors);

static SPEC: HostSpec = HostSpec {
    name: c"ColorsOptions",
    fields: &[
        (c"_colorsOptionsModal", TypeRef::Named(c"BSML", c"ModalView")),
        (c"_selectedColorBG", TypeRef::Named(c"UnityEngine", c"RectTransform")),
    ],
    methods: &[
        HostMethod {
            name: c"get_customSongNoteColors",
            pointer: get_note_colors as *const _,
            invoker: invoke_bool,
            params: &[],
            returns: BOOLEAN,
        },
        HostMethod {
            name: c"set_customSongNoteColors",
            pointer: set_note_colors as *const _,
            invoker: invoke_void_bool,
            params: &[BOOLEAN],
            returns: VOID,
        },
        HostMethod {
            name: c"get_customSongObstacleColors",
            pointer: get_obstacle_colors as *const _,
            invoker: invoke_bool,
            params: &[],
            returns: BOOLEAN,
        },
        HostMethod {
            name: c"set_customSongObstacleColors",
            pointer: set_obstacle_colors as *const _,
            invoker: invoke_void_bool,
            params: &[BOOLEAN],
            returns: VOID,
        },
        HostMethod {
            name: c"get_customSongEnvironmentColors",
            pointer: get_environment_colors as *const _,
            invoker: invoke_bool,
            params: &[],
            returns: BOOLEAN,
        },
        HostMethod {
            name: c"set_customSongEnvironmentColors",
            pointer: set_environment_colors as *const _,
            invoker: invoke_void_bool,
            params: &[BOOLEAN],
            returns: VOID,
        },
    ],
};

fn modal_hidden() {
    let callback = *ON_MODAL_HIDE.lock().expect("the modal hide lock is never poisoned");
    if let Some(callback) = callback {
        callback();
    }
}

/// `controller` is the menu's `StandardLevelDetailViewController`.
pub fn initialize(controller: Obj) {
    let modal_hide_action = unity::safe(unity::obj(delegate::action(modal_hidden)));
    *STATE.lock().expect("the colors lock is never poisoned") = Some(State {
        controller: unity::safe(controller),
        modal_hide_action,
        ..State::default()
    });
}

pub fn dispose() {
    STATE.lock().expect("the colors lock is never poisoned").take();
    *ON_MODAL_HIDE.lock().expect("the modal hide lock is never poisoned") = None;
}

/// Runs after the modal hides through [`dismiss`].
pub fn set_on_modal_hide(callback: Option<fn()>) {
    *ON_MODAL_HIDE.lock().expect("the modal hide lock is never poisoned") = callback;
}

fn modal() -> Obj {
    let host = STATE.lock().expect("the colors lock is never poisoned").as_ref().map(|state| unity::weak(&state.host)).unwrap_or_default();
    unity::get(host, c"_colorsOptionsModal")
}

pub fn show() {
    unity::call_void(modal(), "Show", ());
}

/// Parses the modal once.
pub fn parse() {
    let controller = {
        let state = STATE.lock().expect("the colors lock is never poisoned");
        let Some(state) = state.as_ref() else {
            return;
        };
        if state.host.is_some() {
            return;
        }
        unity::weak(&state.controller)
    };
    let host = unity::obj(host::instantiate(&SPEC, &REGISTRATION));
    if host.is_null() {
        return;
    }
    let parent = unity::transform(unity::get(controller, c"_standardLevelDetailView"));
    if !bsml::parse(assets::COLORS_BSML, unity::handle(parent), unity::handle(host)) {
        error!("Failed to parse the colors modal");
        return;
    }
    let modal = unity::get(host, c"_colorsOptionsModal");
    let position = unity::position(unity::transform(modal));
    let color_scheme_view = post_parse(host);
    if let Some(state) = STATE.lock().expect("the colors lock is never poisoned").as_mut() {
        state.host = unity::safe(host);
        state.modal_position = position;
        state.color_scheme_view = unity::safe(color_scheme_view);
    }
}

fn post_parse(host: Obj) -> Obj {
    let prefab: Obj = match Resources::FindObjectsOfTypeAll_Type0(util::cast(unity::system_type(c"", c"ColorSchemeView"))) {
        Ok(prefabs) => prefabs
            .as_ref()
            .and_then(|prefabs| prefabs.as_slice().first().copied())
            .map(util::cast)
            .unwrap_or_default(),
        Err(error) => {
            error!("Resources.FindObjectsOfTypeAll threw: {error:?}");
            Obj::null()
        }
    };
    let mut view = Obj::null();
    if !prefab.is_null() {
        let instance = UnityObject::Instantiate_Object_Transform6(
            util::cast(unity::game_object(prefab)),
            util::cast::<_, Transform>(unity::get(host, c"_selectedColorBG")),
        )
        .unwrap_or_default();
        view = unity::get_component(util::cast(instance), c"", c"ColorSchemeView");
    } else {
        error!("No ColorSchemeView to copy");
    }
    bsml::set_on_hide(unity::handle(unity::get(host, c"_colorsOptionsModal")), Some(dismiss));
    view
}

/// Hides the modal, then runs the callback from [`set_on_modal_hide`].
pub fn dismiss() {
    let action = STATE.lock().expect("the colors lock is never poisoned").as_ref().map(|state| unity::weak(&state.modal_hide_action)).unwrap_or_default();
    unity::hide_modal(modal(), action);
}

/// `ShowColors`: parses, moves the modal back, shows it and sets colors.
pub fn show_colors(colors: &CustomColors) {
    parse();
    let position = STATE.lock().expect("the colors lock is never poisoned").as_ref().and_then(|state| state.modal_position);
    if let Some(position) = position {
        unity::set_position(unity::transform(modal()), position);
    }
    show();
    set_colors(colors);
}

fn color(color: Option<details::Color>) -> Color {
    let color = color.unwrap_or(VOID_COLOR);
    Color { r: color.r, g: color.g, b: color.b, a: color.a }
}

pub fn set_colors(colors: &CustomColors) {
    let view = STATE.lock().expect("the colors lock is never poisoned").as_ref().map(|state| unity::weak(&state.color_scheme_view)).unwrap_or_default();
    let mut view = util::cast::<_, ColorSchemeView>(view);
    let Some(view) = view.as_mut() else {
        return;
    };
    let result = view.SetColors(
        color(colors.color_left),
        color(colors.color_right),
        color(colors.env_color_left),
        color(colors.env_color_right),
        color(colors.env_color_left_boost),
        color(colors.env_color_right_boost),
        color(colors.obstacle_color),
    );
    if let Err(error) = result {
        error!("SetColors threw: {error:?}");
    }
}
