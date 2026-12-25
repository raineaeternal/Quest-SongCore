//! SongCore's public C ABI, declared in `shared/songcore.h`. It replaces the
//! C++ `SongCore::API` namespace.
//!
//! Strings are UTF-8 `SongCoreStr`s. Those passed in are read during the
//! call. Those passed out are valid until the call or callback returns,
//! except the strings of a held `songcore_level`, which live as long as it.

use std::ffi::c_void;
use std::path::{Path, PathBuf};
use std::ptr::{null, null_mut};
use std::sync::Arc;

use log::warn;
use songcore_core::config::CONFIG;
use songcore_core::level_select::{self, LevelWasSelected};
use songcore_core::registry::{self, CharacteristicInfo, EventKind};
use songcore_core::registry::play_button::DisablingMod;
use songcore_core::songs::{self, Completion, CustomLevel, SongLoader};
use songcore_core::types::BeatmapKey;
use songcore_core::Str;
use quest_hook::libil2cpp::Gc;

// Capabilities

#[unsafe(no_mangle)]
pub extern "C" fn songcore_register_capability(capability: Str) {
    // SAFETY: the caller passes `len` readable bytes.
    registry::capabilities::register(unsafe { capability.read() });
}

#[unsafe(no_mangle)]
pub extern "C" fn songcore_unregister_capability(capability: Str) {
    registry::capabilities::unregister(unsafe { capability.read() });
}

#[unsafe(no_mangle)]
pub extern "C" fn songcore_is_capability_registered(capability: Str) -> bool {
    registry::capabilities::is_registered(unsafe { capability.read() })
}

#[unsafe(no_mangle)]
pub extern "C" fn songcore_capabilities(visit: extern "C" fn(*mut c_void, Str), user: *mut c_void) {
    for capability in registry::capabilities::registered() {
        visit(user, Str::new(&capability));
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn songcore_on_capabilities_updated(
    callback: extern "C" fn(*mut c_void, Str, i32),
    user: *mut c_void,
) -> u64 {
    let user = User(user);
    registry::capabilities::UPDATED.subscribe(move |(capability, kind)| {
        let user = user;
        callback(user.0, Str::new(capability), *kind as i32);
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn songcore_off_capabilities_updated(subscription: u64) -> bool {
    registry::capabilities::UPDATED.unsubscribe(subscription)
}

// Play button

#[repr(C)]
pub struct DisablingModC {
    mod_id: Str,
    reason: Str,
}

fn with_disabling_mods(mods: &[DisablingMod], f: impl FnOnce(*const DisablingModC, usize)) {
    let entries: Vec<DisablingModC> = mods
        .iter()
        .map(|info| DisablingModC {
            mod_id: Str::new(&info.id),
            reason: Str::new(&info.reason),
        })
        .collect();
    f(entries.as_ptr(), entries.len());
}

#[unsafe(no_mangle)]
pub extern "C" fn songcore_disable_play_button(mod_id: Str, reason: Str) {
    // SAFETY: the caller passes each text's `len` readable bytes.
    registry::play_button::disable(unsafe { mod_id.read() }, unsafe { reason.read() });
}

#[unsafe(no_mangle)]
pub extern "C" fn songcore_enable_play_button(mod_id: Str) {
    registry::play_button::enable(unsafe { mod_id.read() });
}

#[unsafe(no_mangle)]
pub extern "C" fn songcore_play_button_disabling_mods(
    visit: extern "C" fn(*mut c_void, *const DisablingModC, usize),
    user: *mut c_void,
) {
    with_disabling_mods(&registry::play_button::disabling_mods(), |mods, count| {
        visit(user, mods, count)
    });
}

#[unsafe(no_mangle)]
pub extern "C" fn songcore_on_play_button_disabling_mods_changed(
    callback: extern "C" fn(*mut c_void, *const DisablingModC, usize),
    user: *mut c_void,
) -> u64 {
    let user = User(user);
    registry::play_button::DISABLING_MODS_CHANGED.subscribe(move |mods| {
        let user = user;
        with_disabling_mods(mods, |mods, count| callback(user.0, mods, count));
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn songcore_off_play_button_disabling_mods_changed(subscription: u64) -> bool {
    registry::play_button::DISABLING_MODS_CHANGED.unsubscribe(subscription)
}

// Characteristics

#[repr(C)]
pub struct CharacteristicC {
    serialized_name: Str,
    compound_id_part_name: Str,
    name_localization_key: Str,
    description_localization_key: Str,
    sorting_order: i32,
    requires_360_movement: bool,
    contains_rotation_events: bool,
    icon: *mut songcore_sprite,
    characteristic_so: *mut songcore_characteristic_so,
}

fn characteristic_c(info: &CharacteristicInfo) -> CharacteristicC {
    CharacteristicC {
        serialized_name: Str::of(&info.serialized_name),
        compound_id_part_name: Str::of(&info.compound_id_part_name),
        name_localization_key: Str::of(&info.name_localization_key),
        description_localization_key: Str::of(&info.description_localization_key),
        sorting_order: info.sorting_order,
        requires_360_movement: info.requires_360_movement,
        contains_rotation_events: info.contains_rotation_events,
        icon: object(info.icon()),
        characteristic_so: object(info.so()),
    }
}

/// The il2cpp classes the ABI hands out by pointer alone. The C++ casts them
/// to its bs_cordl types. See `shared/common.h`.
#[repr(C)]
pub struct songcore_il2cpp_string {
    _opaque: [u8; 0],
}
#[repr(C)]
pub struct songcore_sprite {
    _opaque: [u8; 0],
}
#[repr(C)]
pub struct songcore_beatmap_level {
    _opaque: [u8; 0],
}
#[repr(C)]
pub struct songcore_beatmap_level_data {
    _opaque: [u8; 0],
}
#[repr(C)]
pub struct songcore_beatmap_level_pack {
    _opaque: [u8; 0],
}
#[repr(C)]
pub struct songcore_beatmap_levels_repository {
    _opaque: [u8; 0],
}
#[repr(C)]
pub struct songcore_characteristic_so {
    _opaque: [u8; 0],
}

/// A managed object as one of those opaque pointers.
fn object<T, O>(object: Gc<T>) -> *mut O {
    object.get_pointer().cast_mut().cast()
}

/// A user pointer handed back to the subscriber, on whatever thread the
/// event runs.
#[derive(Clone, Copy)]
struct User(*mut c_void);

// SAFETY: the subscriber promises its pointer may be used from any thread.
unsafe impl Send for User {}
unsafe impl Sync for User {}

/// Registers a new characteristic. SongCore creates and keeps its
/// `BeatmapCharacteristicSO`. Call at `late_load` at the latest.
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "C" fn songcore_register_characteristic(
    icon: *mut songcore_sprite,
    name_localization_key: Str,
    description_localization_key: Str,
    serialized_name: Str,
    compound_id_part_name: Str,
    requires_360_movement: bool,
    contains_rotation_events: bool,
    sorting_order: i32,
) {
    let read = |text: Str| String::from_utf8_lossy(unsafe { text.read() }).into_owned();
    let icon = if icon.is_null() {
        Gc::null()
    } else {
        Gc::new(icon.cast())
    };
    registry::register_characteristic(CharacteristicInfo::create(
        icon,
        &read(name_localization_key),
        &read(description_localization_key),
        &read(serialized_name),
        &read(compound_id_part_name),
        requires_360_movement,
        contains_rotation_events,
        sorting_order,
    ));
}

#[unsafe(no_mangle)]
pub extern "C" fn songcore_unregister_characteristic(serialized_name: Str) {
    let name = String::from_utf8_lossy(unsafe { serialized_name.read() }).into_owned();
    registry::unregister_characteristic(&name);
}

/// Calls `visit` and returns true if a registered characteristic has this
/// serialized name.
#[unsafe(no_mangle)]
pub extern "C" fn songcore_characteristic_by_serialized_name(
    serialized_name: Str,
    visit: extern "C" fn(*mut c_void, *const CharacteristicC),
    user: *mut c_void,
) -> bool {
    let name = String::from_utf8_lossy(unsafe { serialized_name.read() }).into_owned();
    visit_characteristic(registry::registered_characteristic_by_name(&name), visit, user)
}

/// As [`songcore_characteristic_by_serialized_name`], by sorting order.
#[unsafe(no_mangle)]
pub extern "C" fn songcore_characteristic_by_value(
    characteristic: i32,
    visit: extern "C" fn(*mut c_void, *const CharacteristicC),
    user: *mut c_void,
) -> bool {
    visit_characteristic(
        registry::registered_characteristic(songcore_core::types::Characteristic(characteristic)),
        visit,
        user,
    )
}

fn visit_characteristic(
    info: Option<CharacteristicInfo>,
    visit: extern "C" fn(*mut c_void, *const CharacteristicC),
    user: *mut c_void,
) -> bool {
    let Some(info) = info else {
        return false;
    };
    visit(user, &characteristic_c(&info));
    true
}

/// Only the registered ones, as the C++ API's list was.
#[unsafe(no_mangle)]
pub extern "C" fn songcore_characteristics(
    visit: extern "C" fn(*mut c_void, *const CharacteristicC),
    user: *mut c_void,
) {
    for info in registry::registered_characteristics() {
        visit(user, &characteristic_c(&info));
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn songcore_on_characteristics_updated(
    callback: extern "C" fn(*mut c_void, *const CharacteristicC, i32),
    user: *mut c_void,
) -> u64 {
    let user = User(user);
    registry::CHARACTERISTICS_UPDATED
        .subscribe(move |(info, kind): &(CharacteristicInfo, EventKind)| {
            let user = user;
            callback(user.0, &characteristic_c(info), *kind as i32);
        })
}

#[unsafe(no_mangle)]
pub extern "C" fn songcore_off_characteristics_updated(subscription: u64) -> bool {
    registry::CHARACTERISTICS_UPDATED.unsubscribe(subscription)
}

// Completions

/// Owned by the caller; free it with `songcore_completion_free`.
pub struct CompletionC(Completion);

fn completion(completion: Completion) -> *mut CompletionC {
    Box::into_raw(Box::new(CompletionC(completion)))
}

/// # Safety
/// `completion` came from SongCore and was not freed.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn songcore_completion_is_done(completion: *const CompletionC) -> bool {
    unsafe { completion.as_ref() }.is_none_or(|completion| completion.0.is_done())
}

/// Blocks until the work finishes. Never call it on the main thread, which
/// the work may need.
///
/// # Safety
/// As for [`songcore_completion_is_done`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn songcore_completion_wait(completion: *const CompletionC) {
    if let Some(completion) = unsafe { completion.as_ref() } {
        completion.0.wait();
    }
}

/// # Safety
/// As for [`songcore_completion_is_done`]. `completion` is not used again.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn songcore_completion_free(completion: *mut CompletionC) {
    if !completion.is_null() {
        drop(unsafe { Box::from_raw(completion) });
    }
}

// Levels. A `songcore_level` is an `Arc<CustomLevel>`.

/// Holds a level for the caller. Null for none.
fn held(level: Option<Arc<CustomLevel>>) -> *const CustomLevel {
    level.map_or(null(), Arc::into_raw)
}

/// Lends the levels to `visit`.
fn lend(levels: &[Arc<CustomLevel>], visit: impl FnOnce(*const *const CustomLevel, usize)) {
    let levels: Vec<*const CustomLevel> = levels.iter().map(Arc::as_ptr).collect();
    visit(levels.as_ptr(), levels.len());
}

/// Holds `level` past the callback it came from.
///
/// # Safety
/// `level` is a live `songcore_level`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn songcore_level_retain(level: *const CustomLevel) -> *const CustomLevel {
    if !level.is_null() {
        unsafe { Arc::increment_strong_count(level) };
    }
    level
}

/// # Safety
/// `level` came from a SongCore function that returns a held level, or from
/// `songcore_level_retain`, and is released once.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn songcore_level_release(level: *const CustomLevel) {
    if !level.is_null() {
        unsafe { Arc::decrement_strong_count(level) };
    }
}

/// The folder or zip the level was loaded from. A zipped level's files are
/// unpacked elsewhere; see `songcore_level_beatmap_level_data`.
///
/// # Safety
/// `level` is a live `songcore_level`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn songcore_level_path(level: *const CustomLevel) -> Str {
    unsafe { level.as_ref() }.map_or(Str::EMPTY, |level| Str::path(&level.path))
}

/// # Safety
/// `level` is a live `songcore_level`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn songcore_level_id(level: *const CustomLevel) -> Str {
    unsafe { level.as_ref() }.map_or(Str::EMPTY, |level| Str::of(&level.id))
}

/// # Safety
/// `level` is a live `songcore_level`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn songcore_level_hash(level: *const CustomLevel) -> Str {
    unsafe { level.as_ref() }.map_or(Str::EMPTY, |level| Str::of(level.hash()))
}

/// The text of the level's `Info.dat`.
///
/// # Safety
/// `level` is a live `songcore_level`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn songcore_level_info(level: *const CustomLevel) -> Str {
    unsafe { level.as_ref() }.map_or(Str::EMPTY, |level| Str::of(&level.info_text))
}

/// # Safety
/// `level` is a live `songcore_level`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn songcore_level_is_wip(level: *const CustomLevel) -> bool {
    unsafe { level.as_ref() }.is_some_and(|level| level.wip)
}

/// 2 for a V2 or V3 `Info.dat`, 4 for V4.
///
/// # Safety
/// `level` is a live `songcore_level`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn songcore_level_info_version(level: *const CustomLevel) -> i32 {
    match unsafe { level.as_ref() }.map(|level| level.info.version) {
        Some(song_load_rs::info::InfoVersion::V4) => 4,
        Some(_) => 2,
        None => 0,
    }
}

/// The level's `BeatmapLevel`.
///
/// # Safety
/// `level` is a live `songcore_level`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn songcore_level_beatmap_level(
    level: *const CustomLevel,
) -> *mut songcore_beatmap_level {
    unsafe { level.as_ref() }
        .map_or(null_mut(), |level| object(level.object.as_gc()))
}

/// The level's `FileSystemBeatmapLevelData`, over its unpacked files. Made by the
/// first call. Null after logging an error.
///
/// # Safety
/// `level` is a live `songcore_level`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn songcore_level_beatmap_level_data(
    level: *const CustomLevel,
) -> *mut songcore_beatmap_level_data {
    unsafe { level.as_ref() }.map_or(null_mut(), |level| object(level.data()))
}

// Loading

/// Runs `start` with the running game's loader. Without one, there is nothing to
/// wait for.
fn with_songs(work: &str, start: impl FnOnce(Arc<SongLoader>) -> Completion) -> Completion {
    SongLoader::current().map_or_else(
        || {
            warn!("Cannot {work}, the game has not started");
            Completion::done()
        },
        start,
    )
}

fn all_levels() -> Vec<Arc<CustomLevel>> {
    SongLoader::current().map_or_else(Vec::new, |songs| songs.levels.all())
}

#[unsafe(no_mangle)]
pub extern "C" fn songcore_refresh_songs(full: bool) -> *mut CompletionC {
    completion(with_songs("refresh songs", |songs| songs.refresh(full)))
}

#[unsafe(no_mangle)]
pub extern "C" fn songcore_refresh_level_packs() {
    if let Some(songs) = SongLoader::current() {
        songs.refresh_level_packs();
    }
}

/// # Safety
/// `path` holds valid UTF-8 bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn songcore_delete_song(path: Str) -> *mut CompletionC {
    let path = PathBuf::from(String::from_utf8_lossy(unsafe { path.read() }).into_owned());
    completion(with_songs("delete a song", |songs| songs.delete(path)))
}

/// # Safety
/// `level` is a live `songcore_level`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn songcore_delete_level(level: *const CustomLevel) -> *mut CompletionC {
    match unsafe { level.as_ref() } {
        Some(level) => completion(with_songs("delete a song", |songs| songs.delete(level.path.clone()))),
        None => completion(Completion::done()),
    }
}

macro_rules! unit_event {
    ($on:ident, $off:ident, $event:path) => {
        #[unsafe(no_mangle)]
        pub extern "C" fn $on(callback: extern "C" fn(*mut c_void), user: *mut c_void) -> u64 {
            let user = User(user);
            $event.subscribe(move |_| {
                let user = user;
                callback(user.0)
            })
        }

        #[unsafe(no_mangle)]
        pub extern "C" fn $off(subscription: u64) -> bool {
            $event.unsubscribe(subscription)
        }
    };
}

unit_event!(songcore_on_songs_will_refresh, songcore_off_songs_will_refresh, songs::SONGS_WILL_REFRESH);
unit_event!(songcore_on_song_deleted, songcore_off_song_deleted, songs::SONG_DELETED);

macro_rules! repository_event {
    ($on:ident, $off:ident, $event:path) => {
        /// The callback gets the `CustomBeatmapLevelsRepository` the packs
        /// went into.
        #[unsafe(no_mangle)]
        pub extern "C" fn $on(
            callback: extern "C" fn(*mut c_void, *mut songcore_beatmap_levels_repository),
            user: *mut c_void,
        ) -> u64 {
            let user = User(user);
            $event.subscribe(move |repository| {
                let user = user;
                callback(user.0, object(repository.0))
            })
        }

        #[unsafe(no_mangle)]
        pub extern "C" fn $off(subscription: u64) -> bool {
            $event.unsubscribe(subscription)
        }
    };
}

repository_event!(
    songcore_on_custom_level_packs_will_refresh,
    songcore_off_custom_level_packs_will_refresh,
    songs::CUSTOM_LEVEL_PACKS_WILL_REFRESH
);
repository_event!(
    songcore_on_custom_level_packs_refreshed,
    songcore_off_custom_level_packs_refreshed,
    songs::CUSTOM_LEVEL_PACKS_REFRESHED
);

/// The levels are borrowed for the callback.
#[unsafe(no_mangle)]
pub extern "C" fn songcore_on_songs_loaded(
    callback: extern "C" fn(*mut c_void, *const *const CustomLevel, usize),
    user: *mut c_void,
) -> u64 {
    let user = User(user);
    songs::SONGS_LOADED.subscribe(move |levels| {
        let user = user;
        lend(levels, |levels, count| callback(user.0, levels, count));
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn songcore_off_songs_loaded(subscription: u64) -> bool {
    songs::SONGS_LOADED.unsubscribe(subscription)
}

/// The level is borrowed for the callback.
#[unsafe(no_mangle)]
pub extern "C" fn songcore_on_song_will_be_deleted(
    callback: extern "C" fn(*mut c_void, *const CustomLevel),
    user: *mut c_void,
) -> u64 {
    let user = User(user);
    songs::SONG_WILL_BE_DELETED.subscribe(move |level| {
        let user = user;
        callback(user.0, Arc::as_ptr(level));
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn songcore_off_song_will_be_deleted(subscription: u64) -> bool {
    songs::SONG_WILL_BE_DELETED.unsubscribe(subscription)
}

#[unsafe(no_mangle)]
pub extern "C" fn songcore_preferred_level_path(visit: extern "C" fn(*mut c_void, Str), user: *mut c_void) {
    let config = CONFIG.read().expect("the config lock is never poisoned");
    visit(user, Str::path(config.preferred_level_path(false)));
}

#[unsafe(no_mangle)]
pub extern "C" fn songcore_preferred_wip_level_path(visit: extern "C" fn(*mut c_void, Str), user: *mut c_void) {
    let config = CONFIG.read().expect("the config lock is never poisoned");
    visit(user, Str::path(config.preferred_level_path(true)));
}

#[unsafe(no_mangle)]
pub extern "C" fn songcore_root_level_paths(visit: extern "C" fn(*mut c_void, Str), user: *mut c_void) {
    let config = CONFIG.read().expect("the config lock is never poisoned");
    for path in config.level_paths(false) {
        visit(user, Str::path(path));
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn songcore_root_wip_level_paths(visit: extern "C" fn(*mut c_void, Str), user: *mut c_void) {
    let config = CONFIG.read().expect("the config lock is never poisoned");
    for path in config.level_paths(true) {
        visit(user, Str::path(path));
    }
}

/// # Safety
/// `path` holds valid UTF-8 bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn songcore_add_level_path(path: Str, wip: bool) {
    let path = PathBuf::from(String::from_utf8_lossy(unsafe { path.read() }).into_owned());
    let mut config = CONFIG.write().expect("the config lock is never poisoned");
    if config.add_level_path(&path, wip) {
        config.save();
    }
}

/// # Safety
/// `path` holds valid UTF-8 bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn songcore_remove_level_path(path: Str, wip: bool) {
    let path = PathBuf::from(String::from_utf8_lossy(unsafe { path.read() }).into_owned());
    let mut config = CONFIG.write().expect("the config lock is never poisoned");
    if config.remove_level_path(&path, wip) {
        config.save();
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn songcore_are_songs_refreshing() -> bool {
    SongLoader::current().is_some_and(|songs| songs.are_songs_refreshing())
}

#[unsafe(no_mangle)]
pub extern "C" fn songcore_are_songs_loaded() -> bool {
    SongLoader::current().is_some_and(|songs| songs.are_songs_loaded())
}

/// From 0 to 1, and 0 without levels.
#[unsafe(no_mangle)]
pub extern "C" fn songcore_load_progress() -> f32 {
    let (tried, total) = SongLoader::current().map_or((0, 0), |songs| songs.counts());
    tried as f32 / total.max(1) as f32
}

/// The levels are borrowed for the callback.
#[unsafe(no_mangle)]
pub extern "C" fn songcore_all_levels(
    visit: extern "C" fn(*mut c_void, *const *const CustomLevel, usize),
    user: *mut c_void,
) {
    lend(&all_levels(), |levels, count| visit(user, levels, count));
}

/// The custom levels' `BeatmapLevelPack`, or null before the loader starts.
#[unsafe(no_mangle)]
pub extern "C" fn songcore_custom_level_pack() -> *mut songcore_beatmap_level_pack {
    SongLoader::current().map_or(null_mut(), |songs| object(songs.packs.levels.as_gc()))
}

#[unsafe(no_mangle)]
pub extern "C" fn songcore_custom_wip_level_pack() -> *mut songcore_beatmap_level_pack {
    SongLoader::current().map_or(null_mut(), |songs| object(songs.packs.wip.as_gc()))
}

#[unsafe(no_mangle)]
pub extern "C" fn songcore_custom_beatmap_levels_repository() -> *mut songcore_beatmap_levels_repository {
    SongLoader::current().map_or(null_mut(), |songs| object(songs.packs.repository.as_gc()))
}

/// # Safety
/// `path` holds valid UTF-8 bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn songcore_level_by_path(path: Str) -> *const CustomLevel {
    let text = String::from_utf8_lossy(unsafe { path.read() }).into_owned();
    held(SongLoader::current().and_then(|songs| songs.levels.by_path(Path::new(&text))))
}

/// # Safety
/// `level_id` holds valid UTF-8 bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn songcore_level_by_id(level_id: Str) -> *const CustomLevel {
    let id = String::from_utf8_lossy(unsafe { level_id.read() }).into_owned();
    held(SongLoader::current().and_then(|songs| songs.levels.by_id(&id)))
}

/// # Safety
/// `hash` holds valid UTF-8 bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn songcore_level_by_hash(hash: Str) -> *const CustomLevel {
    let hash = String::from_utf8_lossy(unsafe { hash.read() }).into_owned();
    held(SongLoader::current().and_then(|songs| songs.levels.by_hash(&hash)))
}

/// The first level `predicate` accepts, held, or null.
#[unsafe(no_mangle)]
pub extern "C" fn songcore_level_by_function(
    predicate: extern "C" fn(*mut c_void, *const CustomLevel) -> bool,
    user: *mut c_void,
) -> *const CustomLevel {
    held(all_levels().into_iter().find(|level| predicate(user, Arc::as_ptr(level))))
}

// Level select

#[repr(C)]
pub struct LevelSelectedC {
    is_custom: bool,
    is_wip: bool,
    level_id: Str,
    /// Empty when the level has no hash.
    hash: Str,
    /// May be null in the favourites and search views.
    level_pack: *mut songcore_beatmap_level_pack,
    beatmap_level: *mut songcore_beatmap_level,
    beatmap_key: BeatmapKey,
    /// Borrowed for the callback. Null when the level is not custom.
    custom_level: *const CustomLevel,
    /// The characteristic's serialized name, when the level's `Info.dat` has
    /// details for the selected difficulty. Otherwise empty.
    characteristic_name: Str,
}

#[unsafe(no_mangle)]
pub extern "C" fn songcore_on_level_was_selected(
    callback: extern "C" fn(*mut c_void, *const LevelSelectedC),
    user: *mut c_void,
) -> u64 {
    let user = User(user);
    level_select::LEVEL_WAS_SELECTED.subscribe(move |args: &LevelWasSelected| {
        let user = user;
        let selected = LevelSelectedC {
            is_custom: args.is_custom,
            is_wip: args.is_wip,
            level_id: Str::of(&args.level_id),
            hash: Str::of(&args.hash),
            level_pack: object(args.level_pack),
            beatmap_level: object(args.beatmap_level.into()),
            beatmap_key: args.beatmap_key,
            custom_level: args.custom_level.as_ref().map_or(null(), Arc::as_ptr),
            characteristic_name: args
                .characteristic_name
                .as_deref()
                .map_or(Str::EMPTY, Str::of),
        };
        callback(user.0, &selected);
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn songcore_off_level_was_selected(subscription: u64) -> bool {
    level_select::LEVEL_WAS_SELECTED.unsubscribe(subscription)
}
