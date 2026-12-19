//! SongCore's public C ABI, declared in `shared/songcore.h`. It replaces the
//! C++ `SongCore::API` namespace.
//!
//! Strings are UTF-8 `songcore_str`s. Those passed in are read during the
//! call. Those passed out are valid until the call or callback returns,
//! except the strings of a held `songcore_level`, which live as long as it.

use std::ffi::c_void;
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use quest_hook::libil2cpp::Gc;
use songcore_core::level_select::{self, LevelWasSelected};
use songcore_core::loader::CustomLevel;
use songcore_core::registry::{self, CharacteristicInfo, DisablingMod, EventKind};
use songcore_core::songs::{self, Completion, Level};
use songcore_core::state::config;
use songcore_core::types::{BeatmapKey, Characteristic};

#[repr(C)]
#[derive(Clone, Copy)]
pub struct Str {
    data: *const u8,
    len: usize,
}

impl Str {
    const EMPTY: Self = Self { data: std::ptr::null(), len: 0 };

    fn new(text: &[u8]) -> Self {
        Self { data: text.as_ptr(), len: text.len() }
    }

    fn of(text: &str) -> Self {
        Self::new(text.as_bytes())
    }

    fn path(path: &Path) -> Self {
        Self::new(path.as_os_str().as_bytes())
    }

    fn read(self) -> String {
        if self.data.is_null() || self.len == 0 {
            return String::new();
        }
        // SAFETY: the caller passes `len` readable bytes.
        String::from_utf8_lossy(unsafe { std::slice::from_raw_parts(self.data, self.len) }).into_owned()
    }
}

/// A user pointer handed back to the subscriber, on whatever thread the
/// event runs.
#[derive(Clone, Copy)]
struct User(*mut c_void);

// SAFETY: the subscriber promises its pointer may be used from any thread.
unsafe impl Send for User {}
unsafe impl Sync for User {}

fn object<T>(object: Gc<T>) -> *mut c_void {
    object.get_pointer().cast_mut().cast()
}

// Capabilities

#[unsafe(no_mangle)]
pub extern "C" fn songcore_register_capability(capability: Str) {
    registry::register_capability(&capability.read());
}

#[unsafe(no_mangle)]
pub extern "C" fn songcore_unregister_capability(capability: Str) {
    registry::unregister_capability(&capability.read());
}

#[unsafe(no_mangle)]
pub extern "C" fn songcore_is_capability_registered(capability: Str) -> bool {
    registry::is_capability_registered(&capability.read())
}

#[unsafe(no_mangle)]
pub extern "C" fn songcore_capabilities(visit: extern "C" fn(*mut c_void, Str), user: *mut c_void) {
    for capability in registry::capabilities() {
        visit(user, Str::of(&capability));
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn songcore_on_capabilities_updated(
    callback: extern "C" fn(*mut c_void, Str, i32),
    user: *mut c_void,
) -> u64 {
    let user = User(user);
    registry::CAPABILITIES_UPDATED.subscribe(move |(capability, kind)| {
        let user = user;
        callback(user.0, Str::of(capability), *kind as i32);
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn songcore_off_capabilities_updated(subscription: u64) -> bool {
    registry::CAPABILITIES_UPDATED.unsubscribe(subscription)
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
        .map(|info| DisablingModC { mod_id: Str::of(&info.mod_id), reason: Str::of(&info.reason) })
        .collect();
    f(entries.as_ptr(), entries.len());
}

#[unsafe(no_mangle)]
pub extern "C" fn songcore_disable_play_button(mod_id: Str, reason: Str) {
    registry::disable_play_button(&mod_id.read(), &reason.read());
}

#[unsafe(no_mangle)]
pub extern "C" fn songcore_enable_play_button(mod_id: Str) {
    registry::enable_play_button(&mod_id.read());
}

#[unsafe(no_mangle)]
pub extern "C" fn songcore_play_button_disabling_mods(
    visit: extern "C" fn(*mut c_void, *const DisablingModC, usize),
    user: *mut c_void,
) {
    with_disabling_mods(&registry::disabling_mods(), |mods, count| visit(user, mods, count));
}

#[unsafe(no_mangle)]
pub extern "C" fn songcore_on_play_button_disabling_mods_changed(
    callback: extern "C" fn(*mut c_void, *const DisablingModC, usize),
    user: *mut c_void,
) -> u64 {
    let user = User(user);
    registry::PLAY_BUTTON_DISABLING_MODS_CHANGED.subscribe(move |mods| {
        let user = user;
        with_disabling_mods(mods, |mods, count| callback(user.0, mods, count));
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn songcore_off_play_button_disabling_mods_changed(subscription: u64) -> bool {
    registry::PLAY_BUTTON_DISABLING_MODS_CHANGED.unsubscribe(subscription)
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
    icon: *mut c_void,
    characteristic_so: *mut c_void,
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

/// Registers a new characteristic. SongCore creates and keeps its
/// `BeatmapCharacteristicSO`. Call at `late_load` at the latest.
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "C" fn songcore_register_characteristic(
    icon: *mut c_void,
    name_localization_key: Str,
    description_localization_key: Str,
    serialized_name: Str,
    compound_id_part_name: Str,
    requires_360_movement: bool,
    contains_rotation_events: bool,
    sorting_order: i32,
) {
    registry::register_characteristic(CharacteristicInfo::create(
        Gc::new(icon.cast()),
        &name_localization_key.read(),
        &description_localization_key.read(),
        &serialized_name.read(),
        &compound_id_part_name.read(),
        requires_360_movement,
        contains_rotation_events,
        sorting_order,
    ));
}

#[unsafe(no_mangle)]
pub extern "C" fn songcore_unregister_characteristic(serialized_name: Str) {
    registry::unregister_characteristic(&serialized_name.read());
}

/// Calls `visit` and returns true if a registered characteristic has this
/// serialized name.
#[unsafe(no_mangle)]
pub extern "C" fn songcore_characteristic_by_serialized_name(
    serialized_name: Str,
    visit: extern "C" fn(*mut c_void, *const CharacteristicC),
    user: *mut c_void,
) -> bool {
    visit_characteristic(registry::registered_characteristic_by_name(&serialized_name.read()), visit, user)
}

/// As [`songcore_characteristic_by_serialized_name`], by sorting order.
#[unsafe(no_mangle)]
pub extern "C" fn songcore_characteristic_by_value(
    characteristic: i32,
    visit: extern "C" fn(*mut c_void, *const CharacteristicC),
    user: *mut c_void,
) -> bool {
    visit_characteristic(registry::registered_characteristic(Characteristic(characteristic)), visit, user)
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

#[unsafe(no_mangle)]
pub extern "C" fn songcore_characteristics(visit: extern "C" fn(*mut c_void, *const CharacteristicC), user: *mut c_void) {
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
    registry::CHARACTERISTICS_UPDATED.subscribe(move |(info, kind): &(CharacteristicInfo, EventKind)| {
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

fn borrowed(level: &Level) -> *const CustomLevel {
    Arc::as_ptr(level)
}

fn owned(level: Option<Level>) -> *const CustomLevel {
    level.map_or(std::ptr::null(), Arc::into_raw)
}

/// # Safety
/// `level` is null or a live `songcore_level`.
unsafe fn level_ref<'a>(level: *const CustomLevel) -> Option<&'a CustomLevel> {
    unsafe { level.as_ref() }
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

/// # Safety
/// `level` is a live `songcore_level`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn songcore_level_path(level: *const CustomLevel) -> Str {
    unsafe { level_ref(level) }.map_or(Str::EMPTY, |level| Str::path(&level.path))
}

/// # Safety
/// `level` is a live `songcore_level`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn songcore_level_id(level: *const CustomLevel) -> Str {
    unsafe { level_ref(level) }.map_or(Str::EMPTY, |level| Str::of(&level.level_id))
}

/// # Safety
/// `level` is a live `songcore_level`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn songcore_level_hash(level: *const CustomLevel) -> Str {
    unsafe { level_ref(level) }.map_or(Str::EMPTY, |level| Str::of(&level.hash))
}

/// The text of the level's `Info.dat`.
///
/// # Safety
/// `level` is a live `songcore_level`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn songcore_level_info(level: *const CustomLevel) -> Str {
    unsafe { level_ref(level) }.map_or(Str::EMPTY, |level| Str::of(&level.info))
}

/// # Safety
/// `level` is a live `songcore_level`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn songcore_level_is_wip(level: *const CustomLevel) -> bool {
    unsafe { level_ref(level) }.is_some_and(|level| level.wip)
}

/// 2 for a V2 or V3 `Info.dat`, 4 for V4.
///
/// # Safety
/// `level` is a live `songcore_level`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn songcore_level_info_version(level: *const CustomLevel) -> i32 {
    match unsafe { level_ref(level) }.map(CustomLevel::version) {
        Some(song_load_rs::details::SaveDataVersion::V4) => 4,
        Some(_) => 2,
        None => 0,
    }
}

/// The level's `BeatmapLevel`.
///
/// # Safety
/// `level` is a live `songcore_level`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn songcore_level_beatmap_level(level: *const CustomLevel) -> *mut c_void {
    unsafe { level_ref(level) }.map_or(std::ptr::null_mut(), |level| object(level.level()))
}

/// The level's `FileSystemBeatmapLevelData`.
///
/// # Safety
/// `level` is a live `songcore_level`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn songcore_level_beatmap_level_data(level: *const CustomLevel) -> *mut c_void {
    unsafe { level_ref(level) }.map_or(std::ptr::null_mut(), |level| object(level.level_data.as_weak()))
}

// Loading

/// A completion that `start` finishes.
fn tracked(start: impl FnOnce(songs::Done)) -> *mut CompletionC {
    let tracked = Completion::default();
    start(tracked.done());
    completion(tracked)
}

#[unsafe(no_mangle)]
pub extern "C" fn songcore_refresh_songs(full: bool) -> *mut CompletionC {
    tracked(|done| songs::refresh(full, done))
}

#[unsafe(no_mangle)]
pub extern "C" fn songcore_refresh_level_packs() {
    songs::refresh_level_packs();
}

#[unsafe(no_mangle)]
pub extern "C" fn songcore_delete_song(path: Str) -> *mut CompletionC {
    tracked(|done| songs::delete(PathBuf::from(path.read()), done))
}

/// # Safety
/// `level` is a live `songcore_level`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn songcore_delete_level(level: *const CustomLevel) -> *mut CompletionC {
    let path = unsafe { level_ref(level) }.map(|level| level.path.clone());
    tracked(|done| match path {
        Some(path) => songs::delete(path, done),
        None => done(),
    })
}

fn with_levels(levels: &[Level], f: impl FnOnce(*const *const CustomLevel, usize)) {
    let pointers: Vec<*const CustomLevel> = levels.iter().map(borrowed).collect();
    f(pointers.as_ptr(), pointers.len());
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
        /// The callback gets the custom `BeatmapLevelsRepository`.
        #[unsafe(no_mangle)]
        pub extern "C" fn $on(callback: extern "C" fn(*mut c_void, *mut c_void), user: *mut c_void) -> u64 {
            let user = User(user);
            $event.subscribe(move |_| {
                let user = user;
                callback(user.0, songcore_custom_beatmap_levels_repository())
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
        with_levels(levels, |levels, count| callback(user.0, levels, count));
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
        callback(user.0, borrowed(level));
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn songcore_off_song_will_be_deleted(subscription: u64) -> bool {
    songs::SONG_WILL_BE_DELETED.unsubscribe(subscription)
}

#[unsafe(no_mangle)]
pub extern "C" fn songcore_preferred_level_path(visit: extern "C" fn(*mut c_void, Str), user: *mut c_void) {
    visit(user, Str::path(&songs::preferred_level_path(false)));
}

#[unsafe(no_mangle)]
pub extern "C" fn songcore_preferred_wip_level_path(visit: extern "C" fn(*mut c_void, Str), user: *mut c_void) {
    visit(user, Str::path(&songs::preferred_level_path(true)));
}

#[unsafe(no_mangle)]
pub extern "C" fn songcore_root_level_paths(visit: extern "C" fn(*mut c_void, Str), user: *mut c_void) {
    for path in config().root_custom_level_paths {
        visit(user, Str::path(&path));
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn songcore_root_wip_level_paths(visit: extern "C" fn(*mut c_void, Str), user: *mut c_void) {
    for path in config().root_custom_wip_level_paths {
        visit(user, Str::path(&path));
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn songcore_add_level_path(path: Str, wip: bool) {
    songs::add_level_path(Path::new(&path.read()), wip);
}

#[unsafe(no_mangle)]
pub extern "C" fn songcore_remove_level_path(path: Str, wip: bool) {
    songs::remove_level_path(Path::new(&path.read()), wip);
}

#[unsafe(no_mangle)]
pub extern "C" fn songcore_are_songs_refreshing() -> bool {
    songs::are_songs_refreshing()
}

#[unsafe(no_mangle)]
pub extern "C" fn songcore_are_songs_loaded() -> bool {
    songs::are_songs_loaded()
}

#[unsafe(no_mangle)]
pub extern "C" fn songcore_load_progress() -> f32 {
    songs::load_progress()
}

/// The levels are borrowed for the callback.
#[unsafe(no_mangle)]
pub extern "C" fn songcore_all_levels(
    visit: extern "C" fn(*mut c_void, *const *const CustomLevel, usize),
    user: *mut c_void,
) {
    with_levels(&songs::all(), |levels, count| visit(user, levels, count));
}

/// The custom levels' `BeatmapLevelPack`, or null before the loader starts.
#[unsafe(no_mangle)]
pub extern "C" fn songcore_custom_level_pack() -> *mut c_void {
    songs::instance().map_or(std::ptr::null_mut(), |songs| object(songs.custom_pack()))
}

#[unsafe(no_mangle)]
pub extern "C" fn songcore_custom_wip_level_pack() -> *mut c_void {
    songs::instance().map_or(std::ptr::null_mut(), |songs| object(songs.wip_pack()))
}

#[unsafe(no_mangle)]
pub extern "C" fn songcore_custom_beatmap_levels_repository() -> *mut c_void {
    songs::instance().map_or(std::ptr::null_mut(), |songs| object(songs.repository()))
}

/// A held level, or null. Release it with `songcore_level_release`.
#[unsafe(no_mangle)]
pub extern "C" fn songcore_level_by_path(path: Str) -> *const CustomLevel {
    owned(songs::by_path(Path::new(&path.read())))
}

#[unsafe(no_mangle)]
pub extern "C" fn songcore_level_by_id(level_id: Str) -> *const CustomLevel {
    owned(songs::by_id(&level_id.read()))
}

#[unsafe(no_mangle)]
pub extern "C" fn songcore_level_by_hash(hash: Str) -> *const CustomLevel {
    owned(songs::by_hash(&hash.read()))
}

/// The first level `predicate` accepts, held, or null.
#[unsafe(no_mangle)]
pub extern "C" fn songcore_level_by_function(
    predicate: extern "C" fn(*mut c_void, *const CustomLevel) -> bool,
    user: *mut c_void,
) -> *const CustomLevel {
    owned(songs::by_function(|level| predicate(user, borrowed(level))))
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
    level_pack: *mut c_void,
    beatmap_level: *mut c_void,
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
            beatmap_level: object(args.beatmap_level),
            beatmap_key: args.beatmap_key,
            custom_level: args.custom_level.as_ref().map_or(std::ptr::null(), borrowed),
            characteristic_name: args.characteristic_name.as_deref().map_or(Str::EMPTY, Str::of),
        };
        callback(user.0, &selected);
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn songcore_off_level_was_selected(subscription: u64) -> bool {
    level_select::LEVEL_WAS_SELECTED.unsubscribe(subscription)
}
