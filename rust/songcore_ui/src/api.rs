//! SongCore's public C ABI, declared in `shared/songcore.h`. It replaces the
//! C++ `SongCore::API` namespace.
//!
//! Strings are UTF-8 `SongCoreStr`s. Those passed in are read during the
//! call. Those passed out are valid until the call or callback returns,
//! except the strings of a held `songcore_level`, which live as long as it.

use std::ffi::{OsStr, c_void};
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::ptr::{NonNull, null, null_mut};
use std::sync::Arc;

use log::warn;
use quest_hook::libil2cpp::Gc;
use song_load_rs::library::Library;
use song_load_rs::queue::Scope;
use songcore_core::Str;
use songcore_core::config::CONFIG;
use songcore_core::level_select::{self, LevelWasSelected};
use songcore_core::registry::EventKind;
use songcore_core::registry::capabilities::{CAPABILITIES, Capability};
use songcore_core::registry::characteristics::{CHARACTERISTICS, CharacteristicInfo};
use songcore_core::registry::level_packs::LEVEL_PACKS;
use songcore_core::registry::play_button::{DisablingMod, PLAY_BUTTON};
use songcore_core::songs::{CustomLevel, Events, OnDone, Outcome, SongLoader};
use songcore_core::types::BeatmapKey;

// Shared by the sections below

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

// SAFETY: as for `Send`.
unsafe impl Sync for User {}

/// # Safety
/// `path` holds `len` readable bytes.
unsafe fn path_of(path: Str) -> PathBuf {
    // SAFETY: the caller vouches for the bytes.
    PathBuf::from(OsStr::from_bytes(unsafe { path.read() }))
}

// Capabilities

#[unsafe(no_mangle)]
pub extern "C" fn songcore_register_capability(capability: Str) {
    // SAFETY: the caller passes `len` readable bytes.
    CAPABILITIES.register(Capability::new(unsafe { capability.read_string() }));
}

#[unsafe(no_mangle)]
pub extern "C" fn songcore_unregister_capability(capability: Str) {
    // SAFETY: the caller passes `len` readable bytes.
    CAPABILITIES.unregister(Capability::new(unsafe { capability.read_string() }));
}

#[unsafe(no_mangle)]
pub extern "C" fn songcore_is_capability_registered(capability: Str) -> bool {
    // SAFETY: the caller passes `len` readable bytes.
    CAPABILITIES.is_registered(&Capability::new(unsafe { capability.read_string() }))
}

#[unsafe(no_mangle)]
pub extern "C" fn songcore_capabilities(visit: extern "C" fn(*mut c_void, Str), user: *mut c_void) {
    for capability in CAPABILITIES.all() {
        visit(user, Str::of(&capability.normalized()));
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn songcore_on_capabilities_updated(
    callback: extern "C" fn(*mut c_void, Str, i32),
    user: *mut c_void,
) -> u64 {
    let user = User(user);
    CAPABILITIES.updated.subscribe(move |(capability, kind)| {
        let user = user;
        callback(user.0, Str::of(capability.as_str()), *kind as i32);
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn songcore_off_capabilities_updated(subscription: u64) -> bool {
    CAPABILITIES.updated.unsubscribe(subscription)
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
            mod_id: Str::of(&info.id),
            reason: Str::of(&info.reason),
        })
        .collect();
    f(entries.as_ptr(), entries.len());
}

#[unsafe(no_mangle)]
pub extern "C" fn songcore_disable_play_button(mod_id: Str, reason: Str) {
    // SAFETY: the caller passes each text's `len` readable bytes.
    PLAY_BUTTON.disable(unsafe { mod_id.read_string() }, unsafe { reason.read_string() });
}

#[unsafe(no_mangle)]
pub extern "C" fn songcore_enable_play_button(mod_id: Str) {
    // SAFETY: the caller passes `len` readable bytes.
    PLAY_BUTTON.enable(&unsafe { mod_id.read_string() });
}

#[unsafe(no_mangle)]
pub extern "C" fn songcore_play_button_disabling_mods(
    visit: extern "C" fn(*mut c_void, *const DisablingModC, usize),
    user: *mut c_void,
) {
    with_disabling_mods(&PLAY_BUTTON.disabling_mods(), |mods, count| {
        visit(user, mods, count)
    });
}

#[unsafe(no_mangle)]
pub extern "C" fn songcore_on_play_button_disabling_mods_changed(
    callback: extern "C" fn(*mut c_void, *const DisablingModC, usize),
    user: *mut c_void,
) -> u64 {
    let user = User(user);
    PLAY_BUTTON.changed.subscribe(move |mods| {
        let user = user;
        with_disabling_mods(mods, |mods, count| callback(user.0, mods, count));
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn songcore_off_play_button_disabling_mods_changed(subscription: u64) -> bool {
    PLAY_BUTTON.changed.unsubscribe(subscription)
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
    // SAFETY: the caller passes `len` readable bytes.
    let read = |text: Str| unsafe { text.read_string() };
    let icon = if icon.is_null() {
        Gc::null()
    } else {
        Gc::new(icon.cast())
    };
    CHARACTERISTICS.register(CharacteristicInfo::create(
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
    // SAFETY: the caller passes `len` readable bytes.
    let name = unsafe { serialized_name.read_string() };
    CHARACTERISTICS.unregister(&name);
}

/// Calls `visit` and returns true if a registered characteristic has this
/// serialized name.
#[unsafe(no_mangle)]
pub extern "C" fn songcore_characteristic_by_serialized_name(
    serialized_name: Str,
    visit: extern "C" fn(*mut c_void, *const CharacteristicC),
    user: *mut c_void,
) -> bool {
    // SAFETY: the caller passes `len` readable bytes.
    let name = unsafe { serialized_name.read_string() };
    visit_characteristic(CHARACTERISTICS.by_name(&name), visit, user)
}

/// As [`songcore_characteristic_by_serialized_name`], by sorting order.
#[unsafe(no_mangle)]
pub extern "C" fn songcore_characteristic_by_value(
    characteristic: i32,
    visit: extern "C" fn(*mut c_void, *const CharacteristicC),
    user: *mut c_void,
) -> bool {
    visit_characteristic(
        CHARACTERISTICS.by_characteristic(songcore_core::types::Characteristic(characteristic)),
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
    for info in CHARACTERISTICS.all() {
        visit(user, &characteristic_c(&info));
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn songcore_on_characteristics_updated(
    callback: extern "C" fn(*mut c_void, *const CharacteristicC, i32),
    user: *mut c_void,
) -> u64 {
    let user = User(user);
    CHARACTERISTICS.updated
        .subscribe(move |(info, kind): &(CharacteristicInfo, EventKind)| {
            let user = user;
            callback(user.0, &characteristic_c(info), *kind as i32);
        })
}

#[unsafe(no_mangle)]
pub extern "C" fn songcore_off_characteristics_updated(subscription: u64) -> bool {
    CHARACTERISTICS.updated.unsubscribe(subscription)
}

// Levels. A `songcore_level` is an `Arc<CustomLevel>`.

/// Lends the levels to `visit`.
fn lend(levels: &[Arc<CustomLevel>], visit: impl FnOnce(*const *const CustomLevel, usize)) {
    let levels: Vec<*const CustomLevel> = levels.iter().map(Arc::as_ptr).collect();
    visit(levels.as_ptr(), levels.len());
}

/// Holds `level` past the callback or library it came from.
///
/// # Safety
/// `level` is a live `songcore_level`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn songcore_level_retain(level: *const CustomLevel) -> *const CustomLevel {
    if !level.is_null() {
        // SAFETY: the caller vouches for `level`.
        unsafe { Arc::increment_strong_count(level) };
    }
    level
}

/// # Safety
/// `level` came from `songcore_level_retain`, and is released once for each call of it.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn songcore_level_release(level: *const CustomLevel) {
    if !level.is_null() {
        // SAFETY: the caller vouches for `level`.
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
    // SAFETY: the caller vouches for `level`.
    unsafe { level.as_ref() }.map_or(Str::EMPTY, |level| Str::path(&level.path))
}

/// # Safety
/// `level` is a live `songcore_level`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn songcore_level_id(level: *const CustomLevel) -> Str {
    // SAFETY: the caller vouches for `level`.
    unsafe { level.as_ref() }.map_or(Str::EMPTY, |level| Str::of(&level.id))
}

/// # Safety
/// `level` is a live `songcore_level`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn songcore_level_hash(level: *const CustomLevel) -> Str {
    // SAFETY: the caller vouches for `level`.
    unsafe { level.as_ref() }.map_or(Str::EMPTY, |level| Str::of(level.hash()))
}

/// The text of the level's `Info.dat`.
///
/// # Safety
/// `level` is a live `songcore_level`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn songcore_level_info(level: *const CustomLevel) -> Str {
    // SAFETY: the caller vouches for `level`.
    unsafe { level.as_ref() }.map_or(Str::EMPTY, |level| Str::of(&level.info_text))
}

/// # Safety
/// `level` is a live `songcore_level`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn songcore_level_is_wip(level: *const CustomLevel) -> bool {
    // SAFETY: the caller vouches for `level`.
    unsafe { level.as_ref() }.is_some_and(|level| level.wip)
}

/// 2 for a V2 or V3 `Info.dat`, 4 for V4.
///
/// # Safety
/// `level` is a live `songcore_level`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn songcore_level_info_version(level: *const CustomLevel) -> i32 {
    // SAFETY: the caller vouches for `level`.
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
    // SAFETY: the caller vouches for `level`.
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
    // SAFETY: the caller vouches for `level`.
    unsafe { level.as_ref() }.map_or(null_mut(), |level| object(level.data()))
}

// Library. A `songcore_library` is an `Arc<Library<CustomLevel>>`.

/// The current one, held for the caller. Null before the first refresh is done.
#[unsafe(no_mangle)]
pub extern "C" fn songcore_library_current() -> *const Library<CustomLevel> {
    SongLoader::current().and_then(|songs| songs.library()).map_or(null(), Arc::into_raw)
}

/// Holds `library` past the callback it came from.
///
/// # Safety
/// `library` is null or a live `songcore_library`, as for the functions below.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn songcore_library_retain(
    library: *const Library<CustomLevel>,
) -> *const Library<CustomLevel> {
    if !library.is_null() {
        // SAFETY: the caller vouches for `library`.
        unsafe { Arc::increment_strong_count(library) };
    }
    library
}

/// # Safety
/// `library` came from `songcore_library_current` or `songcore_library_retain`, and is
/// released once for each call of them.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn songcore_library_release(library: *const Library<CustomLevel>) {
    if !library.is_null() {
        // SAFETY: the caller vouches for `library`.
        unsafe { Arc::decrement_strong_count(library) };
    }
}

/// Those that are not WIP first.
///
/// # Safety
/// As [`songcore_library_retain`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn songcore_library_levels(
    library: *const Library<CustomLevel>,
    visit: extern "C" fn(*mut c_void, *const *const CustomLevel, usize),
    user: *mut c_void,
) {
    // SAFETY: the caller vouches for `library`.
    let levels = unsafe { library.as_ref() }.map_or(&[][..], Library::all);
    lend(levels, |levels, count| visit(user, levels, count));
}

/// What `find` finds for a text, borrowed from the library. Null for nothing.
///
/// # Safety
/// `library` as [`songcore_library_retain`], and `text` holds `len` readable bytes.
unsafe fn find(
    library: *const Library<CustomLevel>,
    text: Str,
    find: impl for<'a> FnOnce(&'a Library<CustomLevel>, &str) -> Option<&'a Arc<CustomLevel>>,
) -> *const CustomLevel {
    // SAFETY: the caller vouches for both.
    let (library, text) = unsafe { (library.as_ref(), text.read_string()) };
    let found = library.and_then(|library| find(library, &text));
    found.map_or(null(), Arc::as_ptr)
}

/// # Safety
/// As [`find`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn songcore_library_by_id(
    library: *const Library<CustomLevel>,
    id: Str,
) -> *const CustomLevel {
    // SAFETY: the caller vouches for the arguments.
    unsafe { find(library, id, |library, id| library.by_id(id)) }
}

/// # Safety
/// As [`find`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn songcore_library_by_hash(
    library: *const Library<CustomLevel>,
    hash: Str,
) -> *const CustomLevel {
    // SAFETY: the caller vouches for the arguments.
    unsafe { find(library, hash, |library, hash| library.by_hash(hash)) }
}

/// # Safety
/// As [`find`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn songcore_library_by_path(
    library: *const Library<CustomLevel>,
    path: Str,
) -> *const CustomLevel {
    // SAFETY: the caller vouches for the arguments.
    unsafe { find(library, path, |library, path| library.by_path(Path::new(path))) }
}

// Refreshing

/// `songcore_scope`.
const SCOPE_CHANGED: i32 = 1;

/// `songcore_done`, which may be null. Gets a `songcore_result`.
type Done = Option<extern "C" fn(*mut c_void, i32)>;

/// Runs `start` with the running game's loader. Without one, the work fails.
fn with_songs(work: &str, done: Done, user: *mut c_void, start: impl FnOnce(Arc<SongLoader>, OnDone)) {
    let user = User(user);
    let on_done: OnDone = Box::new(move |outcome| {
        let user = user;
        if let Some(done) = done {
            done(user.0, outcome as i32);
        }
    });
    match SongLoader::current() {
        Some(songs) => start(songs, on_done),
        None => {
            warn!("Cannot {work}, the game has not started");
            on_done(Outcome::Failed);
        }
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn songcore_refresh(scope: i32, done: Done, user: *mut c_void) {
    let scope = if scope == SCOPE_CHANGED { Scope::Changed } else { Scope::New };
    with_songs("refresh songs", done, user, |songs, done| songs.refresh(scope, done));
}

/// # Safety
/// `paths` holds `count` texts, each with `len` readable bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn songcore_refresh_folders(
    paths: *const Str,
    count: usize,
    done: Done,
    user: *mut c_void,
) {
    // SAFETY: the caller vouches for the arguments.
    let paths = if count == 0 { &[] } else { unsafe { std::slice::from_raw_parts(paths, count) } };
    let paths = paths.iter().map(|path| unsafe { path_of(*path) }).collect();
    with_songs("refresh songs", done, user, |songs, done| songs.refresh(Scope::Folders(paths), done));
}

/// # Safety
/// `level` is null or a live `songcore_level`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn songcore_delete_level(level: *const CustomLevel, done: Done, user: *mut c_void) {
    let level = (!level.is_null()).then(|| {
        // SAFETY: the caller keeps its reference, so this takes another.
        unsafe {
            Arc::increment_strong_count(level);
            Arc::from_raw(level)
        }
    });
    with_songs("delete a song", done, user, |songs, done| match level {
        Some(level) => songs.delete(level, done),
        None => done(Outcome::Failed),
    });
}

/// Whether a refresh that a mod or the player asked for is running or queued.
#[unsafe(no_mangle)]
pub extern "C" fn songcore_are_songs_refreshing() -> bool {
    SongLoader::current().is_some_and(|songs| songs.is_refreshing())
}

/// From 0 to 1, and 0 without levels.
#[unsafe(no_mangle)]
pub extern "C" fn songcore_load_progress() -> f32 {
    let (finished, total) = SongLoader::current().map_or((0, 0), |songs| songs.progress());
    finished as f32 / total.max(1) as f32
}

// Events

/// What mods subscribed to, for as long as the game's process runs. Mods subscribe when
/// they load, before there is a loader, and a soft restart makes a new one. Every loader
/// forwards its events to these.
pub(crate) static MOD_EVENTS: Events = Events::new();

/// `songcore_library_change`, borrowed for the callback.
#[repr(C)]
pub struct LibraryChangeC {
    library: *const Library<CustomLevel>,
    added: *const *const CustomLevel,
    added_count: usize,
    removed: *const *const CustomLevel,
    removed_count: usize,
}

#[unsafe(no_mangle)]
pub extern "C" fn songcore_on_refresh_started(
    callback: extern "C" fn(*mut c_void),
    user: *mut c_void,
) -> u64 {
    let user = User(user);
    MOD_EVENTS.refresh_started.subscribe(move |()| {
        let user = user;
        callback(user.0);
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn songcore_off_refresh_started(subscription: u64) -> bool {
    MOD_EVENTS.refresh_started.unsubscribe(subscription)
}

/// The callback gets a `songcore_result`.
#[unsafe(no_mangle)]
pub extern "C" fn songcore_on_refresh_ended(
    callback: extern "C" fn(*mut c_void, i32),
    user: *mut c_void,
) -> u64 {
    let user = User(user);
    MOD_EVENTS.refresh_ended.subscribe(move |outcome| {
        let user = user;
        callback(user.0, *outcome as i32);
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn songcore_off_refresh_ended(subscription: u64) -> bool {
    MOD_EVENTS.refresh_ended.unsubscribe(subscription)
}

#[unsafe(no_mangle)]
pub extern "C" fn songcore_on_library_changed(
    callback: extern "C" fn(*mut c_void, *const LibraryChangeC),
    user: *mut c_void,
) -> u64 {
    let user = User(user);
    MOD_EVENTS.library_changed.subscribe(move |change| {
        let user = user;
        lend(&change.added, |added, added_count| {
            lend(&change.removed, |removed, removed_count| {
                let library = Arc::as_ptr(&change.library);
                let change = LibraryChangeC { library, added, added_count, removed, removed_count };
                callback(user.0, &change);
            });
        });
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn songcore_off_library_changed(subscription: u64) -> bool {
    MOD_EVENTS.library_changed.unsubscribe(subscription)
}

/// The level is borrowed for the callback.
#[unsafe(no_mangle)]
pub extern "C" fn songcore_on_level_will_be_deleted(
    callback: extern "C" fn(*mut c_void, *const CustomLevel),
    user: *mut c_void,
) -> u64 {
    let user = User(user);
    MOD_EVENTS.level_will_be_deleted.subscribe(move |level| {
        let user = user;
        callback(user.0, Arc::as_ptr(level));
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn songcore_off_level_will_be_deleted(subscription: u64) -> bool {
    MOD_EVENTS.level_will_be_deleted.unsubscribe(subscription)
}

// Level packs

/// Shows `pack` until it is removed, also after a refresh or a soft restart.
///
/// # Safety
/// `pack` is null or a live `BeatmapLevelPack`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn songcore_add_level_pack(pack: *mut songcore_beatmap_level_pack) {
    if let Some(pack) = NonNull::new(pack) {
        LEVEL_PACKS.add(pack.cast().into());
    }
}

/// # Safety
/// As [`songcore_add_level_pack`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn songcore_remove_level_pack(pack: *mut songcore_beatmap_level_pack) {
    if let Some(pack) = NonNull::new(pack) {
        LEVEL_PACKS.remove(pack.cast().into());
    }
}

// Folders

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
    // SAFETY: the caller vouches for the arguments.
    let path = unsafe { path_of(path) };
    let mut config = CONFIG.write().expect("the config lock is never poisoned");
    if config.add_level_path(&path, wip) {
        config.save();
    }
}

/// # Safety
/// `path` holds valid UTF-8 bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn songcore_remove_level_path(path: Str, wip: bool) {
    // SAFETY: the caller vouches for the arguments.
    let path = unsafe { path_of(path) };
    let mut config = CONFIG.write().expect("the config lock is never poisoned");
    if config.remove_level_path(&path, wip) {
        config.save();
    }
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
