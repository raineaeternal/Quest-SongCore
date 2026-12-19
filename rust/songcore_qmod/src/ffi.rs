//! What C++ calls, declared in `cpp/include/songcore_rs.h`. Keep the two in sync.

use std::ffi::{CStr, CString, OsStr, c_char, c_void};
use std::fs;
use std::io::ErrorKind;
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};

use bs_cordl::BeatmapLevelSaveDataVersion4::BeatmapLevelSaveData;
use bs_cordl::GlobalNamespace::StandardLevelInfoSaveData;
use quest_hook::libil2cpp::{Gc, Il2CppObject};
use song_load_rs::beatmap::BeatmapSource;
use song_load_rs::cache::SongCache;
use song_load_rs::hash::DifficultyFiles;
use song_load_rs::level::{self, LevelFiles};

use crate::api::{capabilities, play_button};
use crate::bridge::{log_error, log_warning};
use crate::config::CONFIG;
use crate::loader::{self, CACHE, Loader};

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

#[unsafe(no_mangle)]
pub extern "C" fn songcore_rs_install_hooks() {
    crate::hooks::install();
}

#[repr(C)]
pub struct CConfig {
    custom_song_note_colors: bool,
    custom_song_obstacle_colors: bool,
    custom_song_environment_colors: bool,
    disable_one_saber_override: bool,
    dont_show_songloader_warning_again: bool,
    level_paths: *const *const c_char,
    level_path_count: usize,
    wip_level_paths: *const *const c_char,
    wip_level_path_count: usize,
}

type ConfigSink = extern "C" fn(context: *mut c_void, config: *const CConfig);

/// Leaves out paths with a NUL, which no file can have.
fn c_paths(paths: &[PathBuf]) -> Vec<CString> {
    paths
        .iter()
        .filter_map(|path| CString::new(path.as_os_str().as_bytes()).ok())
        .collect()
}

/// # Safety
/// `paths` must point to `count` NUL-terminated strings, or `count` be 0.
unsafe fn owned_paths(paths: *const *const c_char, count: usize) -> Vec<PathBuf> {
    (0..count)
        .map(|index| unsafe { path(*paths.add(index)) }.to_owned())
        .collect()
}

#[unsafe(no_mangle)]
pub extern "C" fn songcore_rs_config_get(sink: ConfigSink, context: *mut c_void) {
    let config = CONFIG.read().expect("the config lock is never poisoned");
    let level_paths = c_paths(&config.root_custom_level_paths);
    let level_paths: Vec<_> = level_paths.iter().map(|path| path.as_ptr()).collect();
    let wip_level_paths = c_paths(&config.root_custom_wip_level_paths);
    let wip_level_paths: Vec<_> = wip_level_paths.iter().map(|path| path.as_ptr()).collect();
    let values = CConfig {
        custom_song_note_colors: config.custom_song_note_colors,
        custom_song_obstacle_colors: config.custom_song_obstacle_colors,
        custom_song_environment_colors: config.custom_song_environment_colors,
        disable_one_saber_override: config.disable_one_saber_override,
        dont_show_songloader_warning_again: config.dont_show_songloader_warning_again,
        level_paths: level_paths.as_ptr(),
        level_path_count: level_paths.len(),
        wip_level_paths: wip_level_paths.as_ptr(),
        wip_level_path_count: wip_level_paths.len(),
    };
    sink(context, &values);
}

/// # Safety
/// `values` must be a valid `songcore_rs_config`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn songcore_rs_config_set(values: *const CConfig) {
    let values = unsafe { &*values };
    let mut config = CONFIG.write().expect("the config lock is never poisoned");
    config.custom_song_note_colors = values.custom_song_note_colors;
    config.custom_song_obstacle_colors = values.custom_song_obstacle_colors;
    config.custom_song_environment_colors = values.custom_song_environment_colors;
    config.disable_one_saber_override = values.disable_one_saber_override;
    config.dont_show_songloader_warning_again = values.dont_show_songloader_warning_again;
    config.root_custom_level_paths =
        unsafe { owned_paths(values.level_paths, values.level_path_count) };
    config.root_custom_wip_level_paths =
        unsafe { owned_paths(values.wip_level_paths, values.wip_level_path_count) };
    config.save();
}

#[unsafe(no_mangle)]
pub extern "C" fn songcore_rs_cache_load() -> bool {
    match CACHE
        .write()
        .expect("the cache lock is never poisoned")
        .reload_cache()
    {
        Ok(complete) => complete,
        Err(error) => {
            if error.kind() != ErrorKind::NotFound {
                log_error(&format!("Failed to load the song info cache: {error}"));
            }
            false
        }
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn songcore_rs_clear_unpacked() {
    let folder = CONFIG
        .read()
        .expect("the config lock is never poisoned")
        .unpack_folder();
    if let Err(error) = fs::remove_dir_all(&folder)
        && error.kind() != ErrorKind::NotFound
    {
        log_warning(&format!("Cannot clear {}: {error}", folder.display()));
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn songcore_rs_cache_save() {
    if let Err(error) = CACHE
        .read()
        .expect("the cache lock is never poisoned")
        .save_cache()
    {
        log_error(&format!("Failed to save the song info cache: {error}"));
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
    loader::or_log(level, unsafe { &*loader }.load(level, wip))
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
        unsafe { &*loader }.load_v3(
            &BeatmapSource::Directory(folder.to_owned()),
            folder,
            wip,
            save_data,
        ),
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
        unsafe { &*loader }.load_v4(
            &BeatmapSource::Directory(folder.to_owned()),
            folder,
            wip,
            save_data,
        ),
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
            log_error(&format!("Failed to read {}: {error}", file.display()));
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
            log_error(&format!(
                "No readable info.dat in '{}': {error}",
                folder.display()
            ));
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
            log_warning(&format!("Missing level file '{}'", file.display()));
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
