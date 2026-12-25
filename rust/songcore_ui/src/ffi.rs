//! What C++ calls, declared in `cpp/include/songcore_rs.h`. Keep the two in sync.

use std::ffi::{CStr, CString, OsStr, c_char, c_void};
use std::fs;
use std::io::ErrorKind;
use std::os::unix::ffi::OsStrExt;
use std::path::Path;

use bs_cordl::BeatmapLevelSaveDataVersion4::BeatmapLevelSaveData;
use bs_cordl::GlobalNamespace::{BeatmapLevel, BeatmapLevelsRepository, StandardLevelInfoSaveData};
use log::{error, info, warn};
use quest_hook::libil2cpp::{Gc, NonNullGc, SafePtr};
use song_load_rs::beatmap::BeatmapSource;
use song_load_rs::hash::DifficultyFiles;
use song_load_rs::level::{self, LevelFiles};
use song_load_rs::refresh::{Scope, Search};

use songcore_core::config::{CONFIG, Config};
use songcore_core::loader::{self, CACHE, LevelInfo, Loader};
use songcore_core::overrides;
use songcore_core::registry;
use songcore_core::songs::{self, Done, Host, Located, RuntimeSongLoader};
use songcore_core::types::BeatmapKey;
use songcore_core::{characteristics, level_select};

type TextSink = extern "C" fn(context: *mut c_void, text: *const u16, length: usize);

#[repr(C)]
pub struct CDifficultyFiles {
    beatmap: *const c_char,
    lightshow: *const c_char,
}

#[repr(C)]
pub struct CLevelFiles {
    folder: *const c_char,
    song: *const c_char,
    cover: *const c_char,
    audio_data: *const c_char,
    difficulties: *const CDifficultyFiles,
    difficulty_count: usize,
}

/// # Safety
/// `ptr` must be null or a NUL-terminated string that outlives `'a`.
pub(crate) unsafe fn path<'a>(ptr: *const c_char) -> &'a Path {
    if ptr.is_null() {
        return Path::new("");
    }
    Path::new(OsStr::from_bytes(unsafe { CStr::from_ptr(ptr) }.to_bytes()))
}

/// # Safety
/// `files` and everything it points to must be valid for `'a`.
unsafe fn level_files<'a>(files: *const CLevelFiles, source: &'a BeatmapSource) -> LevelFiles<'a> {
    unsafe {
        let files = &*files;
        let difficulties = if files.difficulty_count == 0 {
            &[]
        } else {
            std::slice::from_raw_parts(files.difficulties, files.difficulty_count)
        };
        LevelFiles {
            source,
            song: path(files.song),
            cover: path(files.cover),
            audio_data: (!files.audio_data.is_null()).then(|| path(files.audio_data)),
            difficulties: difficulties
                .iter()
                .map(|difficulty| DifficultyFiles {
                    beatmap: path(difficulty.beatmap),
                    lightshow: path(difficulty.lightshow),
                })
                .collect(),
        }
    }
}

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

type PathSink = extern "C" fn(context: *mut c_void, path: *const c_char);

/// Leaves out a path with a NUL, which no file can have.
fn send_path(path: &Path, sink: PathSink, context: *mut c_void) {
    if let Ok(path) = CString::new(path.as_os_str().as_bytes()) {
        sink(context, path.as_ptr());
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn songcore_rs_level_paths_get(wip: bool, sink: PathSink, context: *mut c_void) {
    let config = CONFIG.read().expect("the config lock is never poisoned");
    for path in config.level_paths(wip) {
        send_path(path, sink, context);
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn songcore_rs_level_path_preferred(
    wip: bool,
    sink: PathSink,
    context: *mut c_void,
) {
    let config = CONFIG.read().expect("the config lock is never poisoned");
    send_path(config.preferred_level_path(wip), sink, context);
}

/// # Safety
/// `path` must be NUL-terminated.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn songcore_rs_level_path_add(path: *const c_char, wip: bool) {
    let path = unsafe { self::path(path) };
    let mut config = CONFIG.write().expect("the config lock is never poisoned");
    if config.add_level_path(path, wip) {
        config.save();
    } else {
        info!("Already loading levels from {}", path.display());
    }
}

/// # Safety
/// `path` must be NUL-terminated.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn songcore_rs_level_path_remove(path: *const c_char, wip: bool) {
    let path = unsafe { self::path(path) };
    let mut config = CONFIG.write().expect("the config lock is never poisoned");
    if config.remove_level_path(path, wip) {
        config.save();
    } else {
        info!("Not loading levels from {}", path.display());
    }
}

/// # Safety
/// `folder` must be NUL-terminated, and every object null or live and of its class.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn songcore_rs_save_data_v3(
    folder: *const c_char,
) -> *mut StandardLevelInfoSaveData {
    let folder = unsafe { path(folder) };
    loader::or_log(
        folder,
        loader::save_data_v3(&BeatmapSource::Directory(folder.to_owned())),
    )
}

/// # Safety
/// As `songcore_rs_save_data_v3`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn songcore_rs_save_data_v4(
    folder: *const c_char,
) -> *mut BeatmapLevelSaveData {
    let folder = unsafe { path(folder) };
    loader::or_log(
        folder,
        loader::save_data_v4(&BeatmapSource::Directory(folder.to_owned())),
    )
}

/// # Safety
/// As `songcore_rs_save_data_v3`, with `level` for `folder`, and `loader` must be valid with no null field.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn songcore_rs_load_level(
    loader: *const Loader,
    level: *const c_char,
    wip: bool,
) -> *mut BeatmapLevel {
    let level = unsafe { path(level) };
    loader::or_log(
        level,
        unsafe { &*loader }
            .load(level, wip)
            .map(|level| level.object),
    )
}

/// # Safety
/// As `songcore_rs_load_level`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn songcore_rs_load_level_v3(
    loader: *const Loader,
    folder: *const c_char,
    wip: bool,
    save_data: Gc<StandardLevelInfoSaveData>,
) -> *mut BeatmapLevel {
    let folder = unsafe { path(folder) };
    let Some(save_data) = NonNullGc::new(save_data) else {
        warn!("Cannot load {}: save data is null", folder.display());
        return std::ptr::null_mut();
    };
    let source = BeatmapSource::Directory(folder.to_owned());
    let info = LevelInfo::read(&source);
    loader::or_log(
        folder,
        info.and_then(|info| {
            unsafe { &*loader }
                .load_v3(&source, folder, wip, save_data, info)
                .map(|level| level.object)
        }),
    )
}

/// # Safety
/// As `songcore_rs_load_level`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn songcore_rs_load_level_v4(
    loader: *const Loader,
    folder: *const c_char,
    wip: bool,
    save_data: Gc<BeatmapLevelSaveData>,
) -> *mut BeatmapLevel {
    let folder = unsafe { path(folder) };
    let Some(save_data) = NonNullGc::new(save_data) else {
        warn!("Cannot load {}: save data is null", folder.display());
        return std::ptr::null_mut();
    };
    let source = BeatmapSource::Directory(folder.to_owned());
    let info = LevelInfo::read(&source);
    loader::or_log(
        folder,
        info.and_then(|info| {
            unsafe { &*loader }
                .load_v4(&source, folder, wip, save_data, info)
                .map(|level| level.object)
        }),
    )
}

/// # Safety
/// `text` must point to `length` bytes valid for `'a`, or `length` be 0.
unsafe fn bytes<'a>(text: *const u8, length: usize) -> &'a [u8] {
    if length == 0 {
        return &[];
    }
    unsafe { std::slice::from_raw_parts(text, length) }
}

/// What `OneSaberOverride` found for the level being set up.
#[unsafe(no_mangle)]
pub extern "C" fn songcore_rs_one_saber_override(active: bool, one_saber: bool) {
    overrides::set_one_saber(active, one_saber);
}

#[unsafe(no_mangle)]
pub extern "C" fn songcore_rs_note_spawn_lines(level_is_custom: bool, show_lines: bool) {
    overrides::set_note_spawn_lines(level_is_custom, show_lines);
}

/// Called with `context` once, from another thread, when the work is done.
type DoneCallback = extern "C" fn(context: *mut c_void);

/// # Safety
/// `callback` must be callable once with `context`, from any thread.
unsafe fn on_done(callback: DoneCallback, context: *mut c_void) -> Done {
    struct Context(*mut c_void);
    // SAFETY: the caller allows any thread.
    unsafe impl Send for Context {}
    impl Context {
        fn finish(self, callback: DoneCallback) {
            callback(self.0);
        }
    }
    let context = Context(context);
    Box::new(move || context.finish(callback))
}

/// # Safety
/// `owner` must be a live `RuntimeSongLoader` that keeps the objects in
/// `loader` alive, `path` null or NUL-terminated, and `done` callable once with
/// `context` from any thread.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn songcore_rs_songs_refresh(
    owner: Gc<RuntimeSongLoader>,
    loader: *const Loader,
    full: bool,
    path: *const c_char,
    done: DoneCallback,
    context: *mut c_void,
) {
    let done = unsafe { on_done(done, context) };
    let Some(owner) = owner.as_nonnull() else {
        error!("Cannot refresh songs, the song loader is null");
        return done();
    };
    let host = Host {
        owner: SafePtr::new(owner),
        loader: unsafe { *loader },
    };
    let scope = if path.is_null() {
        Scope::every_folder(if full { Search::All } else { Search::New })
    } else {
        Scope::only_folders([unsafe { self::path(path) }.to_owned()])
    };
    songs::update_levels(host, scope, done);
}

/// # Safety
/// `path` must be NUL-terminated, the rest is as `songcore_rs_songs_refresh`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn songcore_rs_song_delete(
    owner: Gc<RuntimeSongLoader>,
    path: *const c_char,
    done: DoneCallback,
    context: *mut c_void,
) {
    let path = unsafe { self::path(path) }.to_owned();
    let done = unsafe { on_done(done, context) };
    let Some(owner) = owner.as_nonnull() else {
        error!("Cannot delete {}, the song loader is null", path.display());
        return done();
    };
    songs::delete_level(SafePtr::new(owner), path, done);
}

#[unsafe(no_mangle)]
pub extern "C" fn songcore_rs_songs_clear() {
    songs::delete_levels_from_memory();
}

type SongSink = extern "C" fn(context: *mut c_void, level: Gc<BeatmapLevel>, wip: bool);

#[unsafe(no_mangle)]
pub extern "C" fn songcore_rs_songs_get(sink: SongSink, context: *mut c_void) {
    for (_, level) in songs::read_levels() {
        sink(context, level.object.object.as_gc(), level.wip);
    }
}

fn object(level: Option<Located>) -> Gc<BeatmapLevel> {
    level.map_or(Gc::null(), |(_, level)| level.object.object.as_gc())
}

/// # Safety
/// `path` must be NUL-terminated.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn songcore_rs_song_by_path(path: *const c_char) -> Gc<BeatmapLevel> {
    object(songs::read_level_by_path(unsafe { self::path(path) }))
}

/// # Safety
/// `id` must point to `length` bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn songcore_rs_song_by_id(id: *const u8, length: usize) -> Gc<BeatmapLevel> {
    let id = str::from_utf8(unsafe { bytes(id, length) });
    object(id.ok().and_then(songs::read_level_by_id))
}

/// # Safety
/// `hash` must point to `length` bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn songcore_rs_song_by_hash(
    hash: *const u8,
    length: usize,
) -> Gc<BeatmapLevel> {
    let hash = str::from_utf8(unsafe { bytes(hash, length) });
    object(hash.ok().and_then(songs::read_level_by_hash))
}

/// # Safety
/// Both objects are null or live game objects.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn songcore_rs_characteristics_init(
    collection: Gc<bs_cordl::GlobalNamespace::BeatmapCharacteristicCollection>,
    settings: Gc<bs_cordl::GlobalNamespace::AppStaticSettingsSO>,
) {
    characteristics::initialize(collection, settings);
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
/// `repository` is a live `CustomBeatmapLevelsRepository` for the call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn songcore_rs_packs_will_refresh(repository: Gc<BeatmapLevelsRepository>) {
    songs::packs_will_refresh(songs::Repository(repository));
}

/// # Safety
/// As `songcore_rs_packs_will_refresh`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn songcore_rs_packs_refreshed(repository: Gc<BeatmapLevelsRepository>) {
    songs::packs_refreshed(songs::Repository(repository));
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

/// A characteristic, for the frozen loader paths that built levels themselves.
#[repr(C)]
pub struct CharacteristicInfo {
    pub sorting_order: i32,
    pub contains_rotation_events: bool,
    /// The serialized name, NUL-terminated, or empty when the name did not fit.
    pub serialized_name: [c_char; 128],
}

/// Fills `out` with the characteristic of this serialized name, custom ones
/// included. False when unknown.
///
/// # Safety
/// `name` points to `length` bytes, and `out` is writable or null.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn songcore_rs_characteristic_by_serialized_name(
    name: *const u8,
    length: usize,
    out: *mut CharacteristicInfo,
) -> bool {
    let Ok(name) = str::from_utf8(unsafe { bytes(name, length) }) else {
        return false;
    };
    let Some(info) = characteristics::by_serialized_name(name) else {
        return false;
    };
    if out.is_null() {
        return true;
    }
    let mut serialized_name = [0; 128];
    for (slot, byte) in serialized_name
        .iter_mut()
        .zip(info.serialized_name.as_bytes().iter().copied())
    {
        *slot = byte as c_char;
    }
    // A name of exactly 128 bytes or longer loses its terminator, so drop it.
    if info.serialized_name.len() >= serialized_name.len() {
        serialized_name = [0; 128];
    }
    unsafe {
        *out = CharacteristicInfo {
            sorting_order: info.sorting_order,
            contains_rotation_events: info.contains_rotation_events,
            serialized_name,
        }
    };
    true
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
    let Some(info) = characteristics::by_characteristic(songcore_core::types::Characteristic(characteristic)) else {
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

// The rest is only for the deprecated C++ `LevelLoader` functions, and goes
// when they do.

/// # Safety
/// `file` must be NUL-terminated and `sink` callable with `context`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn songcore_rs_read_text(
    file: *const c_char,
    sink: TextSink,
    context: *mut c_void,
) -> bool {
    let file = unsafe { path(file) };
    match fs::read_to_string(file) {
        Ok(text) => {
            let text: Vec<u16> = text.encode_utf16().collect();
            sink(context, text.as_ptr(), text.len());
            true
        }
        Err(error) => {
            error!("Failed to read {}: {error}", file.display());
            false
        }
    }
}

/// # Safety
/// As `songcore_rs_read_text`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn songcore_rs_read_info(
    folder: *const c_char,
    sink: TextSink,
    context: *mut c_void,
) -> bool {
    let folder = unsafe { path(folder) };
    let source = BeatmapSource::Directory(folder.to_owned());
    let text = source
        .get_info_dat_name()
        .ok_or_else(|| ErrorKind::NotFound.into())
        .and_then(|info| source.get_file_text(info));
    let text = match text {
        Ok(text) => text,
        Err(error) => {
            error!("No readable info.dat in '{}': {error}", folder.display());
            return false;
        }
    };
    let text: Vec<u16> = text.encode_utf16().collect();
    sink(context, text.as_ptr(), text.len());
    true
}

/// # Safety
/// `files` must be a valid `songcore_rs_level_files`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn songcore_rs_level_verify(files: *const CLevelFiles) -> bool {
    let source = BeatmapSource::Directory(unsafe { path((*files).folder) }.to_owned());
    match unsafe { level_files(files, &source) }.missing_file() {
        Some(file) => {
            warn!("Missing level file '{}'", file.display());
            false
        }
        None => true,
    }
}

/// # Safety
/// As `songcore_rs_level_verify`, and `out` must have room for 41 bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn songcore_rs_level_hash(
    files: *const CLevelFiles,
    out: *mut c_char,
) -> bool {
    let source = BeatmapSource::Directory(unsafe { path((*files).folder) }.to_owned());
    let Some(hash) = loader::level_hash(&unsafe { level_files(files, &source) }) else {
        return false;
    };
    unsafe {
        std::ptr::copy_nonoverlapping(hash.as_ptr().cast(), out, hash.len());
        *out.add(hash.len()) = 0;
    }
    true
}

/// # Safety
/// As `songcore_rs_level_verify`, and `seconds` must be writable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn songcore_rs_level_length(
    files: *const CLevelFiles,
    seconds: *mut f32,
) -> bool {
    let source = BeatmapSource::Directory(unsafe { path((*files).folder) }.to_owned());
    let length = unsafe { level_files(files, &source) }.length(&CACHE);
    if let Some(length) = length {
        unsafe { *seconds = length };
    }
    length.is_some()
}

/// # Safety
/// `folder` must be NUL-terminated.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn songcore_rs_level_set_length(folder: *const c_char, seconds: f32) {
    level::set_length(
        &CACHE,
        &BeatmapSource::Directory(unsafe { path(folder) }.to_owned()),
        seconds,
    );
}

/// # Safety
/// `version` must be NUL-terminated.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn songcore_rs_has_legacy_color_overrides(version: *const c_char) -> bool {
    let version = unsafe { path(version) };
    version
        .to_str()
        .is_some_and(level::has_legacy_color_overrides)
}
