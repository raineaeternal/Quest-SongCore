//! What C++ calls, declared in `cpp/include/songcore_rs.h`. Keep the two in sync.

use std::ffi::{OsStr, c_void};
use std::marker::PhantomData;
use std::os::unix::ffi::OsStrExt;
use std::path::Path;
use std::ptr::null;
use std::sync::Arc;

use beatmap_models::CustomColor;
use bs_cordl::UnityEngine::Sprite;
use bs_cordl::Zenject::DiContainer;
use quest_hook::libil2cpp::{Gc, NonNullGc};
use songcore_core::Str;
use songcore_core::config::{CONFIG, Config};
use songcore_core::icons::IconDictionary;
use songcore_core::level_select;
use songcore_core::overrides::{OneSaberOverride, RotationSpawnLinesOverride};
use songcore_core::play_buttons::PlayButtonsUpdater;
use songcore_core::registry::capabilities::{CAPABILITIES, Capability};
use songcore_core::registry::play_button::{self, PLAY_BUTTON};
use songcore_core::song_list::NavigationControllerUpdater;
use songcore_core::songs::{RuntimeSongLoader, SongLoader};
use songcore_core::types::BeatmapKey;

use crate::api;

/// `songcore_rs_setting`, which only C++ constructs.
#[allow(dead_code)]
#[repr(C)]
pub enum Setting {
    NoteColors,
    ObstacleColors,
    EnvironmentColors,
    DisableOneSaberOverride,
}

impl Setting {
    fn of(self, config: &mut Config) -> &mut bool {
        match self {
            Setting::NoteColors => &mut config.custom_song_note_colors,
            Setting::ObstacleColors => &mut config.custom_song_obstacle_colors,
            Setting::EnvironmentColors => &mut config.custom_song_environment_colors,
            Setting::DisableOneSaberOverride => &mut config.disable_one_saber_override,
        }
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn songcore_rs_setting_get(setting: Setting) -> bool {
    *setting.of(&mut CONFIG.write().expect("the config lock is never poisoned"))
}

#[unsafe(no_mangle)]
pub extern "C" fn songcore_rs_setting_set(setting: Setting, value: bool) {
    let mut config = CONFIG.write().expect("the config lock is never poisoned");
    *setting.of(&mut config) = value;
    config.save();
}

/// # Safety
/// `text` must point to `length` bytes valid for `'a`, or `length` be 0.
unsafe fn bytes<'a>(text: *const u8, length: usize) -> &'a [u8] {
    if length == 0 {
        return &[];
    }
    // SAFETY: the caller vouches for the bytes.
    unsafe { std::slice::from_raw_parts(text, length) }
}

// The state of the services that C++ registers with custom-types. Zenject calls
// their constructors and `Dispose`, on the main thread.

/// The loader for a new `RuntimeSongLoader`. Null after logging an error.
#[unsafe(no_mangle)]
pub extern "C" fn songcore_rs_song_loader_new(container: NonNullGc<DiContainer>) -> *const SongLoader {
    // It has logged the error.
    let Ok(songs) = SongLoader::new(container) else {
        return null();
    };
    songs.events.forward_to(&api::MOD_EVENTS);
    Arc::into_raw(songs)
}

/// # Safety
/// `songs` is from [`songcore_rs_song_loader_new`], not null and not freed.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn songcore_rs_song_loader_start(songs: *const SongLoader) {
    // SAFETY: C++ still owns its reference, so this takes another.
    let songs = unsafe {
        Arc::increment_strong_count(songs);
        Arc::from_raw(songs)
    };
    songs.start();
}

/// # Safety
/// As [`songcore_rs_song_loader_start`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn songcore_rs_song_loader_stop(songs: *const SongLoader) {
    // SAFETY: C++ still owns its reference.
    unsafe { &*songs }.stop();
}

/// # Safety
/// As [`songcore_rs_song_loader_start`]. C++ must not use `songs` again.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn songcore_rs_song_loader_free(songs: *const SongLoader) {
    // SAFETY: C++ gives up its reference. Work in the background may have its own.
    unsafe { Arc::decrement_strong_count(songs) };
}

#[unsafe(no_mangle)]
pub extern "C" fn songcore_rs_one_saber_override_init(
    this: &mut OneSaberOverride,
    container: NonNullGc<DiContainer>,
) {
    this.init(container);
}

#[unsafe(no_mangle)]
pub extern "C" fn songcore_rs_rotation_spawn_lines_override_init(
    this: &mut RotationSpawnLinesOverride,
    container: NonNullGc<DiContainer>,
) {
    this.init(container);
}

/// # Safety
/// `finished` and `total` must be writable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn songcore_rs_refresh_progress(
    loader: Gc<RuntimeSongLoader>,
    finished: *mut usize,
    total: *mut usize,
) {
    let progress = SongLoader::of(loader).map(|songs| songs.progress()).unwrap_or_default();
    // SAFETY: the caller vouches for both pointers.
    unsafe {
        *finished = progress.finished;
        *total = progress.total;
    }
}

/// `LevelSelect::InvokeLevelWasSelected`. `key` is the detail view's
/// `BeatmapKey`, read for the call.
///
/// # Safety
/// `key` points at a live `BeatmapKey` for the call; the objects are null or
/// live game objects.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn songcore_rs_level_selected(
    loader: Gc<RuntimeSongLoader>,
    level_pack: Gc<bs_cordl::GlobalNamespace::BeatmapLevelPack>,
    beatmap_level: Gc<bs_cordl::GlobalNamespace::BeatmapLevel>,
    key: *const BeatmapKey,
) {
    // SAFETY: the caller vouches for `key`.
    unsafe { level_select::select(loader, level_pack, beatmap_level, key) };
}

/// # Safety
/// `capability` must point to `length` bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn songcore_rs_capability_is_registered(
    capability: *const u8,
    length: usize,
) -> bool {
    // SAFETY: the caller vouches for the bytes.
    let capability = String::from_utf8_lossy(unsafe { bytes(capability, length) });
    CAPABILITIES.is_registered(&Capability::new(capability.into_owned()))
}

/// One of the mods keeping the play button disabled. The texts are valid
/// during the call.
#[repr(C)]
pub struct DisablingMod {
    pub mod_id: *const u8,
    pub mod_id_length: usize,
    pub reason: *const u8,
    pub reason_length: usize,
}

type DisablingModSink = extern "C" fn(context: *mut c_void, mods: *const DisablingMod, count: usize);

fn with_disabling_mods(mods: &[play_button::DisablingMod], context: *mut c_void, sink: DisablingModSink) {
    let mods: Vec<DisablingMod> = mods
        .iter()
        .map(|info| DisablingMod {
            mod_id: info.id.as_ptr(),
            mod_id_length: info.id.len(),
            reason: info.reason.as_ptr(),
            reason_length: info.reason.len(),
        })
        .collect();
    sink(context, mods.as_ptr(), mods.len());
}

#[unsafe(no_mangle)]
pub extern "C" fn songcore_rs_play_button_disabling_mods(sink: DisablingModSink, context: *mut c_void) {
    with_disabling_mods(&PLAY_BUTTON.disabling_mods(), context, sink);
}

/// # Safety
/// `context` usable from any thread until unsubscribed.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn songcore_rs_on_play_button_disabling_mods_changed(
    callback: DisablingModSink,
    context: *mut c_void,
) -> u64 {
    struct Context(*mut c_void);
    // SAFETY: the caller's context may be used from any thread until unsubscribed.
    unsafe impl Send for Context {}
    // SAFETY: as for `Send`.
    unsafe impl Sync for Context {}
    let context = Context(context);
    PLAY_BUTTON.changed.subscribe(move |mods| {
        // Name the wrapper whole: the closure must capture it, not its
        // bare pointer field, which is neither `Send` nor `Sync`.
        let context = &context;
        with_disabling_mods(mods, context.0, callback);
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn songcore_rs_off_play_button_disabling_mods_changed(subscription: u64) -> bool {
    PLAY_BUTTON.changed.unsubscribe(subscription)
}

/// `songcore_rs_list`, borrowed for `'a`.
#[repr(C)]
pub struct List<'a, T> {
    data: *const T,
    count: usize,
    items: PhantomData<&'a [T]>,
}

impl<'a, T> List<'a, T> {
    fn of(items: &'a [T]) -> Self {
        List {
            data: items.as_ptr(),
            count: items.len(),
            items: PhantomData,
        }
    }
}

#[repr(C)]
pub struct Contributor {
    name: Str,
    role: Str,
    /// A path, empty for none.
    icon: Str,
}

/// `None` is null in C.
#[repr(C)]
pub struct CustomColors<'a> {
    left: Option<&'a CustomColor>,
    right: Option<&'a CustomColor>,
    env_left: Option<&'a CustomColor>,
    env_right: Option<&'a CustomColor>,
    env_left_boost: Option<&'a CustomColor>,
    env_right_boost: Option<&'a CustomColor>,
    obstacle: Option<&'a CustomColor>,
}

/// `songcore_rs_level_details`.
#[repr(C)]
pub struct LevelDetails<'a> {
    requirements: List<'a, Str>,
    suggestions: List<'a, Str>,
    warnings: List<'a, Str>,
    information: List<'a, Str>,
    contributors: List<'a, Contributor>,
    colors: Option<&'a CustomColors<'a>>,
    one_saber: Option<&'a bool>,
}

/// What the custom level and difficulty in `key` say about themselves. `visit`
/// always runs once, with null if there is nothing.
///
/// # Safety
/// `key` points at a live `BeatmapKey` for the call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn songcore_rs_level_details_of(
    loader: Gc<RuntimeSongLoader>,
    key: *const BeatmapKey,
    visit: extern "C" fn(context: *mut c_void, details: *const LevelDetails),
    context: *mut c_void,
) {
    // SAFETY: the caller vouches for `key`.
    let key = unsafe { &*key };
    // Find the level and what this difficulty says.
    let Some(difficulty) = SongLoader::of(loader).and_then(|songs| songs.difficulty(key)) else {
        return visit(context, null());
    };
    let Some(details) = difficulty.details() else {
        return visit(context, null());
    };
    let level = &difficulty.level;

    // C++ gets pointers into these locals, so they must live until after `visit`.
    let texts = |texts: &[String]| texts.iter().map(|text| Str::of(text)).collect::<Vec<_>>();
    let [requirements, suggestions, warnings, information] = [
        texts(&details.requirements),
        texts(&details.suggestions),
        texts(&details.warnings),
        texts(&details.information),
    ];
    let contributors = &level.details.contributors;
    let icon = |icon: &String| (!icon.is_empty()).then(|| level.folder.join(icon));
    let icons: Vec<_> = contributors.iter().map(|contributor| icon(&contributor.icon_path)).collect();
    let contributors: Vec<_> = contributors
        .iter()
        .zip(&icons)
        .map(|(contributor, icon)| Contributor {
            name: Str::of(&contributor.name),
            role: Str::of(&contributor.role),
            icon: icon.as_deref().map_or(Str::EMPTY, Str::path),
        })
        .collect();
    let colors = (!details.colors.is_empty()).then_some(&details.colors).map(|colors| CustomColors {
        left: colors.color_left.as_ref(),
        right: colors.color_right.as_ref(),
        env_left: colors.env_color_left.as_ref(),
        env_right: colors.env_color_right.as_ref(),
        env_left_boost: colors.env_color_left_boost.as_ref(),
        env_right_boost: colors.env_color_right_boost.as_ref(),
        obstacle: colors.obstacle_color.as_ref(),
    });
    let details = LevelDetails {
        requirements: List::of(&requirements),
        suggestions: List::of(&suggestions),
        warnings: List::of(&warnings),
        information: List::of(&information),
        contributors: List::of(&contributors),
        colors: colors.as_ref(),
        one_saber: details.one_saber.as_ref(),
    };
    visit(context, &details);
}

// `PlayButtonsUpdater` and `NavigationControllerUpdater`, on the main thread.

#[unsafe(no_mangle)]
pub extern "C" fn songcore_rs_play_buttons_initialize(this: NonNullGc<PlayButtonsUpdater>) {
    PlayButtonsUpdater::initialize(this);
}

#[unsafe(no_mangle)]
pub extern "C" fn songcore_rs_play_buttons_dispose(this: &PlayButtonsUpdater) {
    this.dispose();
}

/// `key` is live for the call.
#[unsafe(no_mangle)]
pub extern "C" fn songcore_rs_play_buttons_level_selected(
    this: &mut PlayButtonsUpdater,
    key: &BeatmapKey,
) {
    this.level_selected(key);
}

#[unsafe(no_mangle)]
pub extern "C" fn songcore_rs_song_list_initialize(this: NonNullGc<NavigationControllerUpdater>) {
    NavigationControllerUpdater::initialize(this);
}

#[unsafe(no_mangle)]
pub extern "C" fn songcore_rs_song_list_dispose(this: &NavigationControllerUpdater) {
    this.dispose();
}

/// The dictionary with the icons in the folders of levels, for `IconCache` to keep. Null without a
/// loader.
#[unsafe(no_mangle)]
pub extern "C" fn songcore_rs_path_icons(loader: Gc<RuntimeSongLoader>) -> Gc<IconDictionary> {
    SongLoader::of(loader).map(|songs| songs.icons.dictionary()).unwrap_or_default()
}

/// The icon in a level's folder. Null if there is no such file. Main thread.
///
/// # Safety
/// `path` is readable for the call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn songcore_rs_icon_for_path(loader: Gc<RuntimeSongLoader>, path: Str) -> Gc<Sprite> {
    // SAFETY: the caller vouches for `path`.
    let path = Path::new(OsStr::from_bytes(unsafe { path.read() }));
    SongLoader::of(loader).map(|songs| songs.icons.get(path)).unwrap_or_default()
}
