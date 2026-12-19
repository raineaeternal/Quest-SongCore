//! The colour half of `OverrideColorsAndRotationEventsHooks.cpp`: a map's own
//! colours replace the player's scheme, as far as the config allows.

use bs_cordl::GlobalNamespace::ColorScheme;
use bs_cordl::UnityEngine::Color;
use log::error;
use quest_hook::hook;
use quest_hook::libil2cpp::{ByRef, Gc, Il2CppObject};
use songcore_core::songs;
use songcore_core::state::config;
use songcore_core::types::BeatmapKey;
use songcore_core::util::{self, Any};

pub fn install() {
    install!(gameplay_core_scene_setup_data_ctor,);
}

fn color(color: song_load_rs::details::Color) -> Color {
    Color { r: color.r, g: color.g, b: color.b, a: color.a }
}

fn get_color(
    mut scheme: Gc<ColorScheme>,
    getter: fn(&mut ColorScheme) -> quest_hook::libil2cpp::Result<Color>,
) -> Color {
    let black = Color { r: 0.0, g: 0.0, b: 0.0, a: 0.0 };
    let Some(scheme) = scheme.as_mut() else {
        return black;
    };
    getter(scheme).unwrap_or_else(|error| {
        error!("ColorScheme getter threw: {error:?}");
        black
    })
}

fn is_default(color: &Color) -> bool {
    color.r == 0.0 && color.g == 0.0 && color.b == 0.0 && color.a == 0.0
}

/// The base scheme with the map's colours merged in, or null when all colour
/// overrides are off or the map has none.
fn override_color_scheme(base: Gc<ColorScheme>, level: Gc<Any>, key: &BeatmapKey) -> Gc<ColorScheme> {
    let config = config();
    if !config.custom_song_obstacle_colors && !config.custom_song_environment_colors && !config.custom_song_note_colors {
        return Gc::null();
    }
    let Some(custom_level) = songs::by_object(util::cast(level)) else {
        return Gc::null();
    };
    let Some(colors) = custom_level.difficulty_details(key).and_then(|details| details.custom_colors.clone()) else {
        return Gc::null();
    };

    let mut saber_a = get_color(base, ColorScheme::get_saberAColor);
    let mut saber_b = get_color(base, ColorScheme::get_saberBColor);
    let mut environment_0 = get_color(base, ColorScheme::get_environmentColor0);
    let mut environment_1 = get_color(base, ColorScheme::get_environmentColor1);
    let mut environment_w = get_color(base, ColorScheme::get_environmentColorW);
    let mut environment_0_boost = get_color(base, ColorScheme::get_environmentColor0Boost);
    let mut environment_1_boost = get_color(base, ColorScheme::get_environmentColor1Boost);
    let mut environment_w_boost = get_color(base, ColorScheme::get_environmentColorWBoost);
    let mut obstacles = get_color(base, ColorScheme::get_obstaclesColor);

    let set = |target: &mut Color, value: Option<song_load_rs::details::Color>| {
        if let Some(value) = value {
            *target = color(value);
        }
    };
    if config.custom_song_obstacle_colors {
        set(&mut obstacles, colors.obstacle_color);
    }
    if config.custom_song_note_colors {
        set(&mut saber_a, colors.color_left);
        set(&mut saber_b, colors.color_right);
    }
    // Environment colours fall back to the map's note colours before the base.
    set(&mut environment_0, colors.color_left);
    set(&mut environment_1, colors.color_right);
    if config.custom_song_environment_colors {
        set(&mut environment_0, colors.env_color_left);
        set(&mut environment_1, colors.env_color_right);
        set(&mut environment_w, colors.env_color_white);
        set(&mut environment_0_boost, colors.env_color_left_boost);
        set(&mut environment_1_boost, colors.env_color_right_boost);
        set(&mut environment_w_boost, colors.env_color_white_boost);
    }
    let use_override_boost_colors = !is_default(&environment_0_boost) && !is_default(&environment_1_boost);
    let name = || util::string("SongCoreOverrideColorScheme");
    ColorScheme::New_Il2CppString_Il2CppString__cordl_bool_Il2CppString__cordl_bool__cordl_bool_Color_Color__cordl_bool_Color_Color_Color__cordl_bool_Color_Color_Color_Color1(
        name(),
        name(),
        true,
        name(),
        false,
        true,
        saber_a,
        saber_b,
        true,
        environment_0,
        environment_1,
        environment_w,
        use_override_boost_colors,
        environment_0_boost,
        environment_1_boost,
        environment_w_boost,
        obstacles,
    )
    .unwrap_or_default()
}

// The colour scheme is swapped as it goes into the gameplay setup data, as PC
// SongCore does with set_colorScheme during Init.
#[hook("", "GameplayCoreSceneSetupData", ".ctor")]
fn gameplay_core_scene_setup_data_ctor(
    this: &mut Il2CppObject,
    beatmap_key: ByRef<BeatmapKey>,
    beatmap_level: Gc<Any>,
    gameplay_modifiers: Gc<Il2CppObject>,
    player_specific_settings: Gc<Il2CppObject>,
    practice_settings: Gc<Il2CppObject>,
    target_environment_info: Gc<Il2CppObject>,
    original_environment_info: Gc<Il2CppObject>,
    color_scheme: Gc<ColorScheme>,
    settings_manager: Gc<Il2CppObject>,
    audio_clip_async_loader: Gc<Il2CppObject>,
    beatmap_data_loader: Gc<Il2CppObject>,
    beatmap_levels_entitlement_model: Gc<Il2CppObject>,
    enable_beatmap_data_caching: bool,
    environments_list_model: Gc<Il2CppObject>,
    allow_null_beatmap_level_data: bool,
    beatmap_levels_model: Gc<Il2CppObject>,
    beatmap_level_data: Gc<Il2CppObject>,
) {
    let mut color_scheme = color_scheme;
    let override_scheme = override_color_scheme(color_scheme, beatmap_level, &beatmap_key);
    if !override_scheme.is_null() {
        color_scheme = override_scheme;
    }
    gameplay_core_scene_setup_data_ctor.original(
        this,
        beatmap_key,
        beatmap_level,
        gameplay_modifiers,
        player_specific_settings,
        practice_settings,
        target_environment_info,
        original_environment_info,
        color_scheme,
        settings_manager,
        audio_clip_async_loader,
        beatmap_data_loader,
        beatmap_levels_entitlement_model,
        enable_beatmap_data_caching,
        environments_list_model,
        allow_null_beatmap_level_data,
        beatmap_levels_model,
        beatmap_level_data,
    )
}
