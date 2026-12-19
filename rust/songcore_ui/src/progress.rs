//! `ProgressBar.cpp`: a world-space canvas on the menu floor that shows
//! song loading progress and short messages.

use std::sync::Mutex;

use bs_cordl::TMPro::TextAlignmentOptions;
use bs_cordl::UnityEngine::UI::{Image_FillMethod, Image_Type};
use bs_cordl::UnityEngine::{Color, Rect, RenderMode, Sprite, Texture2D, Time, Vector2, Vector3};
use log::error;
use songcore_core::{songs, util};
use songcore_il2cpp::bsml::Gradient;
use songcore_il2cpp::delegate;

use crate::unity::{self, Obj};

const HEADER_TEXT: &str = "Loading songs <size=60%><mspace=0.35em>[0000/0000]</mspace></size>";
const PLUGIN_TEXT: &str = "SongCore Loader";
const HEADER_TEXT_SIZE: f32 = 15.0;
const PLUGIN_TEXT_SIZE: f32 = 9.0;
const PUSH: i32 = 1;

const FLAGS: [&str; 12] = [
    "#e40303;#ff8c00;#ffed00;#008026;#004dff;#450787;#e40303",
    "#59c9f4;#f1a5b5;#ffffff;#f1a5b5;#59c9f4",
    "#d52c01;#fd9a57;#ffffff;#d1619f;#a20161;#d52c01",
    "#078e70;#26ceaa;#98e8c1;#ffffff;#7bade2;#5049cb;#3d1a78;#078e70",
    "#d0036d;#d0036d;#9a4f96;#0037a3;#0037a3;#d0036d",
    "#000000;#808080;#ffffff;#800080;#000000",
    "#3da542;#a8d379;#ffffff;#a9a9a9;#000000;#3da542",
    "#f11a85;#f11a85;#ffd900;#ffd900;#1bb3ff;#1bb3ff;#f11a85",
    "#f9ee33;#000000;#9c59cf;#2d2d2d;#f9ee33",
    "#ac77d0;#ac77d0;#ffffff;#ffffff;#4b8124;#4b8124;#ac77d0",
    "#ff75a2;#f5f5f5;#be18d6;#2c2c2c;#333ebd;#ff75a2",
    "#000000;#bcc4c6;#ffffff;#b9f480;#ffffff;#bcc4c6;#000000",
];
const RAINBOW: &str = "#ff6060;#ffa060;#ffff60;#a0ff60;#60ff60;#60ffa0;#60ffff;#60a0ff;#6060ff;#a060ff;#ff60ff;#ff60a0;#ff6060";

static GRADIENTS: std::sync::OnceLock<(Vec<Gradient>, Gradient)> = std::sync::OnceLock::new();

fn is_june() -> bool {
    let seconds = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|now| now.as_secs())
        .unwrap_or_default() as libc::time_t;
    let mut local: libc::tm = unsafe { std::mem::zeroed() };
    // SAFETY: both pointers are valid for the call.
    !unsafe { libc::localtime_r(&seconds, &mut local) }.is_null() && local.tm_mon == 5
}

fn random_index(count: usize) -> usize {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|now| now.subsec_nanos())
        .unwrap_or_default();
    nanos as usize % count
}

/// `GetGradient`: a pride flag in June, else the rainbow.
fn gradient() -> Gradient {
    let (flags, rainbow) = GRADIENTS.get_or_init(|| {
        (FLAGS.iter().map(|flag| Gradient::parse(flag)).collect(), Gradient::parse(RAINBOW))
    });
    if is_june() { flags[random_index(flags.len())] } else { *rainbow }
}

struct State {
    game_scenes_manager: Option<unity::Safe>,
    transition_action: Option<unity::Safe>,
    canvas: Option<unity::Safe>,
    canvas_group: Option<unity::Safe>,
    header_text: Option<unity::Safe>,
    loading_bar: Option<unity::Safe>,
    canvas_display_timer: Option<f32>,
    update_song_counter: bool,
    showing_message: bool,
    be_gay: bool,
    gay_time: f32,
    gradient: Gradient,
    subscriptions: [u64; 2],
}

static STATE: Mutex<Option<State>> = Mutex::new(None);

fn with_state<R>(f: impl FnOnce(&mut State) -> R) -> Option<R> {
    STATE.lock().expect("the progress bar lock is never poisoned").as_mut().map(f)
}

fn vector2(x: f32, y: f32) -> Vector2 {
    Vector2 { x, y }
}

fn vector3(x: f32, y: f32, z: f32) -> Vector3 {
    Vector3 { x, y, z }
}

fn color(r: f32, g: f32, b: f32, a: f32) -> Color {
    Color { r, g, b, a }
}

fn delta_time() -> f32 {
    Time::get_deltaTime().unwrap_or_else(|error| {
        error!("Time.get_deltaTime threw: {error:?}");
        0.0
    })
}

fn set_enabled(component: Obj, enabled: bool) {
    unity::call_void(component, "set_enabled", (enabled,));
}

fn text(canvas_rect: Obj, text: &str, font_size: f32, position: Vector2, size: Vector2) -> Obj {
    let created = unity::obj(songcore_il2cpp::bsml::create_text(
        unity::handle(canvas_rect),
        text,
        font_size,
        (position.x, position.y),
    ));
    let rect = unity::transform(created);
    unity::call_void(rect, "SetParent", (canvas_rect, false));
    unity::call_void(rect, "set_anchoredPosition", (vector2(position.x, position.y),));
    unity::call_void(rect, "set_sizeDelta", (size,));
    unity::set_text(created, text);
    unity::call_void(created, "set_fontSize", (font_size,));
    created
}

fn image(name: &str, canvas_transform: Obj, size: Vector2) -> Obj {
    let image = unity::add_component(unity::new_game_object(name), c"UnityEngine.UI", c"Image");
    let rect = unity::transform(image);
    unity::call_void(rect, "SetParent", (canvas_transform, false));
    unity::call_void(rect, "set_sizeDelta", (size,));
    image
}

fn transition_did_start(transition: i32, _: f32) {
    // The canvas survives scene changes, but its menu tick cannot finish a
    // fade in gameplay.
    if transition == PUSH {
        disable_immediately();
    }
}

/// `game_scenes_manager` is the app's `GameScenesManager`.
pub fn initialize(game_scenes_manager: Obj) {
    let transition_action = unity::obj(delegate::int_float(
        unity::handler_class(game_scenes_manager, "add_transitionDidStartEvent"),
        transition_did_start,
    ));
    unity::call_void(game_scenes_manager, "add_transitionDidStartEvent", (transition_action,));

    let game_object = unity::new_unnamed_game_object();
    unity::dont_destroy_on_load(game_object);
    let transform = unity::transform(game_object);
    unity::call_void(transform, "set_position", (vector3(0.0, 0.05, 3.0),));
    unity::call_void(transform, "set_eulerAngles", (vector3(90.0, 0.0, 0.0),));
    unity::call_void(transform, "set_localScale", (vector3(0.02, 0.02, 0.02),));

    let canvas = unity::add_component(game_object, c"UnityEngine", c"Canvas");
    let canvas_group = unity::add_component(game_object, c"UnityEngine", c"CanvasGroup");
    let curved_canvas_settings = unity::add_component(game_object, c"HMUI", c"CurvedCanvasSettings");
    unity::call_void(curved_canvas_settings, "SetRadius", (0.0f32,));
    unity::call_void(canvas_group, "set_alpha", (0.0f32,));
    unity::call_void(canvas, "set_renderMode", (RenderMode::WorldSpace,));
    set_enabled(canvas, true);

    let canvas_transform = unity::transform(canvas);
    unity::call_void(canvas_transform, "set_sizeDelta", (vector2(100.0, 50.0),));

    let plugin_name_text = text(
        canvas_transform,
        PLUGIN_TEXT,
        PLUGIN_TEXT_SIZE,
        vector2(20.0, -10.0),
        vector2(120.0, 20.0),
    );
    unity::call_void(plugin_name_text, "set_alignment", (TextAlignmentOptions::Right,));
    let header_text = text(canvas_transform, HEADER_TEXT, HEADER_TEXT_SIZE, vector2(0.0, 15.0), vector2(120.0, 20.0));
    // C++ aligns the plugin text a second time here, not the header.
    unity::call_void(plugin_name_text, "set_alignment", (TextAlignmentOptions::Left,));

    let loading_bar_size = vector2(120.0, 10.0);
    let loading_bg = image("Background", canvas_transform, vector2(120.0, 10.0));
    unity::call_void(loading_bg, "set_color", (color(0.0, 0.0, 0.0, 0.2),));

    let loading_bar = image("Loading Bar", canvas_transform, loading_bar_size);
    let texture = Texture2D::get_whiteTexture().unwrap_or_default();
    let (width, height): (i32, i32) = (
        unity::call(util::cast(texture), "get_width", ()).unwrap_or(0),
        unity::call(util::cast(texture), "get_height", ()).unwrap_or(0),
    );
    let rect = Rect { m_XMin: 0.0, m_YMin: 0.0, m_Width: width as f32, m_Height: height as f32 };
    let sprite = Sprite::Create_Texture2D_Rect_Vector2_f32_u32_6(texture, rect, vector2(1.0, 1.0), 100.0, 1)
        .unwrap_or_default();
    unity::call_void(loading_bar, "set_sprite", (sprite,));
    unity::call_void(loading_bar, "set_type", (Image_Type::Filled,));
    unity::call_void(loading_bar, "set_fillMethod", (Image_FillMethod::Horizontal,));
    unity::call_void(loading_bar, "set_color", (color(1.0, 1.0, 1.0, 0.5),));

    let subscriptions = [
        songs::SONGS_WILL_REFRESH.subscribe(|_| songs_will_refresh()),
        songs::SONGS_LOADED.subscribe(|levels| songs_loaded(levels.len())),
    ];
    *STATE.lock().expect("the progress bar lock is never poisoned") = Some(State {
        game_scenes_manager: unity::safe(game_scenes_manager),
        transition_action: unity::safe(transition_action),
        canvas: unity::safe(canvas),
        canvas_group: unity::safe(canvas_group),
        header_text: unity::safe(header_text),
        loading_bar: unity::safe(loading_bar),
        canvas_display_timer: None,
        update_song_counter: false,
        showing_message: false,
        be_gay: false,
        gay_time: 0.0,
        gradient: gradient(),
        subscriptions,
    });

    if songs::are_songs_loaded() {
        songs_loaded(songs::all_levels().len());
    } else if songs::are_songs_refreshing() {
        songs_will_refresh();
    }
}

pub fn dispose() {
    let Some(state) = STATE.lock().expect("the progress bar lock is never poisoned").take() else {
        return;
    };
    let canvas = unity::weak(&state.canvas);
    if unity::alive(canvas) {
        unity::destroy(unity::game_object(canvas));
    }
    songs::SONGS_WILL_REFRESH.unsubscribe(state.subscriptions[0]);
    songs::SONGS_LOADED.unsubscribe(state.subscriptions[1]);
    unity::call_void(
        unity::weak(&state.game_scenes_manager),
        "remove_transitionDidStartEvent",
        (unity::weak(&state.transition_action),),
    );
}

pub fn show_message(message: &str, time: f32) {
    with_state(|state| {
        unity::set_text(unity::weak(&state.header_text), message);
        set_enabled(unity::weak(&state.canvas), true);
        state.showing_message = true;
        state.canvas_display_timer = Some(time);
    });
}

fn songs_will_refresh() {
    with_state(|state| {
        state.showing_message = true;
        state.update_song_counter = true;
        set_enabled(unity::weak(&state.canvas), true);
        unity::set_text(unity::weak(&state.header_text), HEADER_TEXT);
        state.canvas_display_timer = None;
    });
}

fn songs_loaded(count: usize) {
    with_state(|state| {
        state.showing_message = true;
        state.update_song_counter = false;
        unity::set_text(
            unity::weak(&state.header_text),
            &format!("Loaded Songs! <size=60%><mspace=0.35em>[{count:04} total]</mspace></size>"),
        );
        state.be_gay = true;
        state.gradient = gradient();
        state.canvas_display_timer = Some(5.0);
    });
}

/// Every menu frame.
pub fn tick() {
    with_state(|state| {
        let canvas = unity::weak(&state.canvas);
        let enabled: bool = unity::alive(canvas) && unity::call(canvas, "get_enabled", ()).unwrap_or(false);
        if !enabled {
            return;
        }

        let delta_time = delta_time();
        if let Some(timer) = state.canvas_display_timer.as_mut() {
            *timer -= delta_time;
            if *timer < 0.0 {
                state.canvas_display_timer = None;
                state.showing_message = false;
            }
        }

        let canvas_group = unity::weak(&state.canvas_group);
        if unity::alive(canvas_group) {
            let delta = 4.0 * self::delta_time();
            let alpha: f32 = unity::call(canvas_group, "get_alpha", ()).unwrap_or(0.0);
            let alpha = if state.showing_message { (alpha + delta).min(1.0) } else { (alpha - delta).max(0.0) };
            unity::call_void(canvas_group, "set_alpha", (alpha,));
            if alpha == 0.0 {
                set_enabled(canvas, false);
                state.be_gay = false;
            }
        }

        if state.update_song_counter {
            let (loaded, total) = songs::load_counts();
            unity::set_text(
                unity::weak(&state.header_text),
                &format!("Loading songs <size=60%><mspace=0.35em>[{loaded:04}/{total:04}]</mspace></size>"),
            );
        }

        let loading_bar = unity::weak(&state.loading_bar);
        unity::call_void(loading_bar, "set_fillAmount", (songs::load_progress(),));

        // UpdateLoadingBarColor
        let bar_color = if state.be_gay {
            state.gay_time += self::delta_time() * 0.3;
            let [r, g, b, _] = state.gradient.sample(state.gay_time);
            color(f32::from(r) / 256.0, f32::from(g) / 256.0, f32::from(b) / 256.0, 1.0)
        } else {
            color(1.0, 1.0, 1.0, 0.5)
        };
        unity::call_void(loading_bar, "set_color", (bar_color,));
    });
}

fn disable_immediately() {
    with_state(|state| {
        state.canvas_display_timer = None;
        state.showing_message = false;
        state.be_gay = false;
        let canvas = unity::weak(&state.canvas);
        if unity::alive(canvas) {
            set_enabled(canvas, false);
        }
        let canvas_group = unity::weak(&state.canvas_group);
        if unity::alive(canvas_group) {
            unity::call_void(canvas_group, "set_alpha", (0.0f32,));
        }
    });
}
