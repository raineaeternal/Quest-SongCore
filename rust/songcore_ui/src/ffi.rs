//! What C++ calls, declared in `cpp/include/songcore_rs.h`. Keep the two in sync.

use std::ffi::{c_char, c_void};
use std::ptr::null;
use std::sync::Arc;

use bs_cordl::Zenject::DiContainer;
use log::error;
use quest_hook::libil2cpp::{Gc, NonNullGc};

use songcore_core::config::{CONFIG, Config};
use songcore_core::overrides::{OneSaberOverride, RotationSpawnLinesOverride};
use songcore_core::registry;
use songcore_core::songs::{self, SongLoader};
use songcore_core::types::{BeatmapKey, Characteristic};
use songcore_core::level_select;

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
    unsafe { std::slice::from_raw_parts(text, length) }
}

// The state of the services that C++ registers with custom-types. Zenject calls
// their constructors and `Dispose`, on the main thread.

type Container = NonNullGc<DiContainer>;

/// The loader for a new `RuntimeSongLoader`. Null after logging an error.
#[unsafe(no_mangle)]
pub extern "C" fn songcore_rs_song_loader_new(container: Container) -> *const SongLoader {
    match SongLoader::new(container) {
        Ok(songs) => Arc::into_raw(songs),
        Err(error) => {
            error!("Cannot load songs: {error:#}");
            null()
        }
    }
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
    unsafe { &*songs }.stop();
}

/// # Safety
/// As [`songcore_rs_song_loader_start`]. C++ must not use `songs` again.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn songcore_rs_song_loader_free(songs: *const SongLoader) {
    // Work in the background may have its own reference.
    unsafe { Arc::decrement_strong_count(songs) };
}

#[unsafe(no_mangle)]
pub extern "C" fn songcore_rs_one_saber_override_init(
    this: &mut OneSaberOverride,
    container: Container,
) {
    this.init(container);
}

#[unsafe(no_mangle)]
pub extern "C" fn songcore_rs_rotation_spawn_lines_override_init(
    this: &mut RotationSpawnLinesOverride,
    container: Container,
) {
    this.init(container);
}

/// # Safety
/// Both must be writable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn songcore_rs_song_counts(tried: *mut usize, total: *mut usize) {
    unsafe { (*tried, *total) = songs::current().map_or((0, 0), |songs| songs.counts()) };
}

/// `LevelSelect::InvokeLevelWasSelected`. `key` is the detail view's
/// `BeatmapKey`, read for the call.
///
/// # Safety
/// `key` points at a live `BeatmapKey` for the call; the objects are null or
/// live game objects.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn songcore_rs_level_selected(
    level_pack: Gc<bs_cordl::GlobalNamespace::BeatmapLevelPack>,
    beatmap_level: Gc<bs_cordl::GlobalNamespace::BeatmapLevel>,
    key: *const BeatmapKey,
) {
    // SAFETY: the caller vouches for `key`.
    unsafe { level_select::select(level_pack, beatmap_level, key) };
}

/// # Safety
/// `capability` must point to `length` bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn songcore_rs_capability_is_registered(
    capability: *const u8,
    length: usize,
) -> bool {
    registry::capabilities::is_registered(unsafe { bytes(capability, length) })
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

fn with_disabling_mods(context: *mut c_void, sink: DisablingModSink) {
    let mods = registry::play_button::disabling_mods();
    let entries: Vec<DisablingMod> = mods
        .iter()
        .map(|info| DisablingMod {
            mod_id: info.id.as_ptr(),
            mod_id_length: info.id.len(),
            reason: info.reason.as_ptr(),
            reason_length: info.reason.len(),
        })
        .collect();
    sink(context, entries.as_ptr(), entries.len());
}

#[unsafe(no_mangle)]
pub extern "C" fn songcore_rs_play_button_disabling_mods(sink: DisablingModSink, context: *mut c_void) {
    with_disabling_mods(context, sink);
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
    unsafe impl Sync for Context {}
    let context = Context(context);
    registry::play_button::DISABLING_MODS_CHANGED.subscribe(move |mods| {
        let mods: Vec<DisablingMod> = mods
            .iter()
            .map(|info| DisablingMod {
                mod_id: info.id.as_ptr(),
                mod_id_length: info.id.len(),
                reason: info.reason.as_ptr(),
                reason_length: info.reason.len(),
            })
            .collect();
        // Name the wrapper whole: the closure must capture it, not its
        // bare pointer field, which is neither `Send` nor `Sync`.
        let context = &context;
        callback(context.0, mods.as_ptr(), mods.len());
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn songcore_rs_off_play_button_disabling_mods_changed(subscription: u64) -> bool {
    registry::play_button::DISABLING_MODS_CHANGED.unsubscribe(subscription)
}

/// Copies the serialized name of the characteristic with this value, custom
/// ones included, as NUL-terminated UTF-8. False when unknown or the buffer
/// is too small.
///
/// # Safety
/// `out` has `out_length` writable bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn songcore_rs_characteristic_name(
    characteristic: i32,
    out: *mut c_char,
    out_length: usize,
) -> bool {
    let Some(info) = songs::current()
        .and_then(|songs| songs.characteristics.by_characteristic(Characteristic(characteristic)))
    else {
        return false;
    };
    let name = info.serialized_name.as_bytes();
    if name.len() + 1 > out_length {
        return false;
    }
    // SAFETY: `out` has room for the name and its terminator.
    unsafe {
        std::ptr::copy_nonoverlapping(name.as_ptr().cast::<c_char>(), out, name.len());
        *out.add(name.len()) = 0;
    }
    true
}
