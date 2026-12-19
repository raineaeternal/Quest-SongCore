//! What C++ calls, declared in `cpp/include/songcore_rs.h`. Keep the two in sync.

use std::ffi::{CStr, CString, OsStr, c_char, c_void};
use std::fs;
use std::io::ErrorKind;
use std::os::unix::ffi::OsStrExt;
use std::path::Path;

use bs_cordl::BeatmapLevelSaveDataVersion4::BeatmapLevelSaveData;
use bs_cordl::GlobalNamespace::StandardLevelInfoSaveData;
use log::{error, info, warn};
use quest_hook::libil2cpp::{Gc, Il2CppObject, SafePtr};
use song_load_rs::beatmap::BeatmapSource;
use song_load_rs::hash::DifficultyFiles;
use song_load_rs::level::{self, LevelFiles};

use crate::api::{capabilities, play_button};
use crate::config::{CONFIG, Config};
use crate::loader::{self, CACHE, Loader};
use crate::overrides;
use crate::songs::{self, Done, Host, Level};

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
unsafe fn path<'a>(ptr: *const c_char) -> &'a Path {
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
) -> *mut Il2CppObject {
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
) -> *mut Il2CppObject {
    let folder = unsafe { path(folder) };
    loader::or_log(
        folder,
        unsafe { &*loader }
            .load_v3(
                &BeatmapSource::Directory(folder.to_owned()),
                folder,
                wip,
                save_data,
            )
            .map(|level| level.object),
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
) -> *mut Il2CppObject {
    let folder = unsafe { path(folder) };
    loader::or_log(
        folder,
        unsafe { &*loader }
            .load_v4(
                &BeatmapSource::Directory(folder.to_owned()),
                folder,
                wip,
                save_data,
            )
            .map(|level| level.object),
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

/// # Safety
/// `capability` must point to `length` bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn songcore_rs_capability_register(capability: *const u8, length: usize) {
    capabilities::register(unsafe { bytes(capability, length) });
}

/// # Safety
/// As `songcore_rs_capability_register`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn songcore_rs_capability_unregister(capability: *const u8, length: usize) {
    capabilities::unregister(unsafe { bytes(capability, length) });
}

/// # Safety
/// As `songcore_rs_capability_register`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn songcore_rs_capability_is_registered(
    capability: *const u8,
    length: usize,
) -> bool {
    capabilities::is_registered(unsafe { bytes(capability, length) })
}

/// # Safety
/// Both texts must point to as many bytes as their length.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn songcore_rs_play_button_disable(
    mod_id: *const u8,
    mod_id_length: usize,
    reason: *const u8,
    reason_length: usize,
) {
    play_button::disable(unsafe { bytes(mod_id, mod_id_length) }, unsafe {
        bytes(reason, reason_length)
    });
}

/// # Safety
/// `mod_id` must point to `mod_id_length` bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn songcore_rs_play_button_enable(mod_id: *const u8, mod_id_length: usize) {
    play_button::enable(unsafe { bytes(mod_id, mod_id_length) });
}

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
/// `loader` alive, and `done` callable once with `context` from any thread.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn songcore_rs_songs_refresh(
    owner: Gc<Il2CppObject>,
    loader: *const Loader,
    full: bool,
    done: DoneCallback,
    context: *mut c_void,
) {
    let host = Host {
        owner: SafePtr::new(owner),
        loader: unsafe { *loader },
    };
    songs::refresh(host, full, unsafe { on_done(done, context) });
}

/// # Safety
/// `path` must be NUL-terminated, the rest is as `songcore_rs_songs_refresh`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn songcore_rs_song_delete(
    owner: Gc<Il2CppObject>,
    path: *const c_char,
    done: DoneCallback,
    context: *mut c_void,
) {
    let path = unsafe { self::path(path) }.to_owned();
    songs::delete(SafePtr::new(owner), path, unsafe { on_done(done, context) });
}

#[unsafe(no_mangle)]
pub extern "C" fn songcore_rs_songs_clear() {
    songs::clear();
}

type SongSink = extern "C" fn(context: *mut c_void, level: Gc<Il2CppObject>, wip: bool);

#[unsafe(no_mangle)]
pub extern "C" fn songcore_rs_songs_get(sink: SongSink, context: *mut c_void) {
    for level in songs::all() {
        sink(context, level.object.as_weak(), level.wip);
    }
}

fn object(level: Option<Level>) -> Gc<Il2CppObject> {
    level.map_or(Gc::null(), |level| level.object.as_weak())
}

/// # Safety
/// `path` must be NUL-terminated.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn songcore_rs_song_by_path(path: *const c_char) -> Gc<Il2CppObject> {
    object(songs::by_path(unsafe { self::path(path) }))
}

/// # Safety
/// `id` must point to `length` bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn songcore_rs_song_by_id(id: *const u8, length: usize) -> Gc<Il2CppObject> {
    let id = str::from_utf8(unsafe { bytes(id, length) });
    object(id.ok().and_then(songs::by_id))
}

/// # Safety
/// `hash` must point to `length` bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn songcore_rs_song_by_hash(
    hash: *const u8,
    length: usize,
) -> Gc<Il2CppObject> {
    let hash = str::from_utf8(unsafe { bytes(hash, length) });
    object(hash.ok().and_then(songs::by_hash))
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
