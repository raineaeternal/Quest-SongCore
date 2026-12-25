//! `OverrideColorsAndRotationEventsHooks.cpp`'s one live hook: the map's
//! custom colors reach the gameplay scene as the color scheme is assigned
//! into `GameplayCoreSceneSetupData`, mirroring how PC SongCore patches
//! `set_colorScheme` during the level transition. The rotation-events half of
//! that file was already disabled in the C++ (`ContainsRotationEvents` is too
//! small to hook), and so stays.

use anyhow::Result;
use beatmap_models::CustomColor;
use bs_cordl::GlobalNamespace::{
    AudioClipAsyncLoader, BeatmapDataLoader, BeatmapLevel, BeatmapLevelsEntitlementModel,
    BeatmapLevelsModel, ColorScheme, EnvironmentInfoSO, EnvironmentsListModel,
    GameplayCoreSceneSetupData, GameplayModifiers, IBeatmapLevelData, PlayerSpecificSettings,
    PracticeSettings, SettingsManager,
};
use bs_cordl::UnityEngine::Color;
use lapiz_rs::affinity_hook;
use lapiz_rs::zenject::DiContainer;
use log::{error, warn};
use quest_hook::libil2cpp::{ByRef, Gc, Il2CppString};

use crate::config::CONFIG;
use crate::songs::{RuntimeSongLoader, SongLoader};
use crate::types::BeatmapKey;
use crate::utils::ExceptionText;

pub fn install(container: &mut DiContainer) {
    install_in!(container, gameplay_core_scene_setup_data_ctor,);
}

fn is_clear(color: &Color) -> bool {
    color.r == 0.0 && color.g == 0.0 && color.b == 0.0 && color.a == 0.0
}

/// `base` with the map's colors merged in, or `base` itself when every color override is
/// off or the map has none.
fn override_color_scheme(
    loader: Gc<RuntimeSongLoader>,
    base: Gc<ColorScheme>,
    key: &BeatmapKey,
) -> Result<Gc<ColorScheme>> {
    let (obstacles_on, environment_on, notes_on) = {
        let config = CONFIG.read().expect("the config lock is never poisoned");
        (
            config.custom_song_obstacle_colors,
            config.custom_song_environment_colors,
            config.custom_song_note_colors,
        )
    };
    if !obstacles_on && !environment_on && !notes_on {
        return Ok(base);
    }
    // Find the colors of this difficulty.
    let Some(songs) = SongLoader::of(loader) else {
        return Ok(base);
    };
    let Some(custom) = songs.level_by_id(&key.level_id()) else {
        return Ok(base);
    };
    let Some(info) = songs.characteristics.by_characteristic(key.characteristic) else {
        warn!("Unknown characteristic, cannot get override color scheme");
        return Ok(base);
    };
    let Some(colors) = custom
        .difficulty_details(&info.serialized_name, key.difficulty.0)
        .map(|details| details.colors)
        .filter(|colors| !colors.is_empty())
    else {
        return Ok(base);
    };

    // The base scheme's colors, taken through the getters, as the C++ did. The
    // map's colors apply without a base scheme too, on top of clear ones.
    let base_color = |getter: fn(&mut ColorScheme) -> quest_hook::libil2cpp::Result<Color>| {
        match base.as_nonnull() {
            Some(mut scheme) => getter(&mut scheme).exception_text(),
            None => Ok(Color::default()),
        }
    };
    let mut saber_a = base_color(ColorScheme::get_saberAColor)?;
    let mut saber_b = base_color(ColorScheme::get_saberBColor)?;
    let mut environment_0 = base_color(ColorScheme::get_environmentColor0)?;
    let mut environment_1 = base_color(ColorScheme::get_environmentColor1)?;
    let mut environment_w = base_color(ColorScheme::get_environmentColorW)?;
    let mut environment_0_boost = base_color(ColorScheme::get_environmentColor0Boost)?;
    let mut environment_1_boost = base_color(ColorScheme::get_environmentColor1Boost)?;
    let mut environment_w_boost = base_color(ColorScheme::get_environmentColorWBoost)?;
    let mut obstacles = base_color(ColorScheme::get_obstaclesColor)?;

    let set = |target: &mut Color, value: Option<CustomColor>| {
        if let Some(CustomColor { r, g, b, a }) = value {
            *target = Color { r, g, b, a };
        }
    };
    // Replace what the map sets and the player allows.
    if obstacles_on {
        set(&mut obstacles, colors.obstacle_color);
    }
    if notes_on {
        set(&mut saber_a, colors.color_left);
        set(&mut saber_b, colors.color_right);
    }
    // Environment colors fall back to the map's note colors before the base.
    set(&mut environment_0, colors.color_left);
    set(&mut environment_1, colors.color_right);
    if environment_on {
        set(&mut environment_0, colors.env_color_left);
        set(&mut environment_1, colors.env_color_right);
        set(&mut environment_w, colors.env_color_white);
        set(&mut environment_0_boost, colors.env_color_left_boost);
        set(&mut environment_1_boost, colors.env_color_right_boost);
        set(&mut environment_w_boost, colors.env_color_white_boost);
    }
    // Without both boost colors, the game uses the normal ones.
    let use_boost = !is_clear(&environment_0_boost) && !is_clear(&environment_1_boost);
    let name = Il2CppString::new("SongCoreOverrideColorScheme");
    ColorScheme::New_Il2CppString_Il2CppString__cordl_bool_Il2CppString__cordl_bool__cordl_bool_Color_Color__cordl_bool_Color_Color_Color__cordl_bool_Color_Color_Color_Color1(
        name,
        name,
        true,
        name,
        false,
        true,
        saber_a,
        saber_b,
        true,
        environment_0,
        environment_1,
        environment_w,
        use_boost,
        environment_0_boost,
        environment_1_boost,
        environment_w_boost,
        obstacles,
    )
    .exception_text()
}

#[affinity_hook("", "GameplayCoreSceneSetupData", ".ctor")]
#[inject(RuntimeSongLoader)]
fn gameplay_core_scene_setup_data_ctor(
    this: &mut GameplayCoreSceneSetupData,
    beatmap_key: ByRef<BeatmapKey>,
    beatmap_level: Gc<BeatmapLevel>,
    gameplay_modifiers: Gc<GameplayModifiers>,
    player_specific_settings: Gc<PlayerSpecificSettings>,
    practice_settings: Gc<PracticeSettings>,
    target_environment_info: Gc<EnvironmentInfoSO>,
    original_environment_info: Gc<EnvironmentInfoSO>,
    color_scheme: Gc<ColorScheme>,
    settings_manager: Gc<SettingsManager>,
    audio_clip_async_loader: Gc<AudioClipAsyncLoader>,
    beatmap_data_loader: Gc<BeatmapDataLoader>,
    beatmap_levels_entitlement_model: Gc<BeatmapLevelsEntitlementModel>,
    enable_beatmap_data_caching: bool,
    environments_list_model: Gc<EnvironmentsListModel>,
    allow_null_beatmap_level_data: bool,
    beatmap_levels_model: Gc<BeatmapLevelsModel>,
    beatmap_level_data: Gc<IBeatmapLevelData>,
) {
    let loader = gameplay_core_scene_setup_data_ctor.injected();
    let color_scheme = override_color_scheme(loader, color_scheme, &beatmap_key).unwrap_or_else(|error| {
        error!("Cannot override the colors: {error:#}");
        color_scheme
    });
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
    );
}
