//! What C++ calls, declared in `cpp/include/songcore_rs.h`. Keep the two in sync.

use std::ffi::{CStr, OsStr, c_char, c_void};
use std::io::ErrorKind;
use std::os::unix::ffi::OsStrExt;
use std::path::Path;

use bs_cordl::BeatmapLevelSaveDataVersion4::BeatmapLevelSaveData;
use bs_cordl::GlobalNamespace::StandardLevelInfoSaveData;
use quest_hook::libil2cpp::{Gc, Il2CppObject};
use song_load_rs::hash::DifficultyFiles;
use song_load_rs::level::{self, LevelFiles};

use crate::bridge::{log_error, log_warning};
use crate::loader::{self, CACHE, Loader};

const CACHE_FILE: &str =
    "/sdcard/ModData/com.beatgames.beatsaber/Mods/SongCore/CachedSongData.json";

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
unsafe fn level_files<'a>(files: *const CLevelFiles) -> LevelFiles<'a> {
    unsafe {
        let files = &*files;
        let difficulties = if files.difficulty_count == 0 {
            &[]
        } else {
            std::slice::from_raw_parts(files.difficulties, files.difficulty_count)
        };
        LevelFiles {
            folder: path(files.folder),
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

#[unsafe(no_mangle)]
pub extern "C" fn songcore_rs_cache_load() -> bool {
    match CACHE.load(Path::new(CACHE_FILE)) {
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
pub extern "C" fn songcore_rs_cache_save() {
    if let Err(error) = CACHE.save(Path::new(CACHE_FILE)) {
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
    loader::or_log(folder, loader::save_data_v3(folder))
}

/// # Safety
/// As `songcore_rs_save_data_v3`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn songcore_rs_save_data_v4(
    folder: *const c_char,
) -> *mut BeatmapLevelSaveData {
    let folder = unsafe { path(folder) };
    loader::or_log(folder, loader::save_data_v4(folder))
}

/// # Safety
/// As `songcore_rs_save_data_v3`, and `loader` must be valid with no null field.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn songcore_rs_load_level(
    loader: *const Loader,
    folder: *const c_char,
    wip: bool,
) -> *mut Il2CppObject {
    let folder = unsafe { path(folder) };
    loader::or_log(folder, unsafe { &*loader }.load(folder, wip))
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
    loader::or_log(folder, unsafe { &*loader }.load_v3(folder, wip, save_data))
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
    loader::or_log(folder, unsafe { &*loader }.load_v4(folder, wip, save_data))
}

// The rest is only for the deprecated C++ `LevelLoader` functions, and goes
// when they do.

fn send(text: &str, sink: TextSink, context: *mut c_void) {
    let text: Vec<u16> = text.encode_utf16().collect();
    sink(context, text.as_ptr(), text.len());
}

/// # Safety
/// `file` must be NUL-terminated and `sink` callable with `context`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn songcore_rs_read_text(
    file: *const c_char,
    sink: TextSink,
    context: *mut c_void,
) -> bool {
    let file = unsafe { path(file) };
    match level::read_text(file) {
        Ok(text) => {
            send(&text, sink, context);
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
    let text = level::info_path(folder).and_then(|info| level::read_text(&info).ok());
    let Some(text) = text else {
        log_error(&format!("No readable info.dat in '{}'", folder.display()));
        return false;
    };
    send(&text, sink, context);
    true
}

/// # Safety
/// `files` must be a valid `songcore_rs_level_files`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn songcore_rs_level_verify(files: *const CLevelFiles) -> bool {
    match unsafe { level_files(files) }.missing_file() {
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
    let Some(hash) = loader::level_hash(&unsafe { level_files(files) }) else {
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
    let length = unsafe { level_files(files) }.length(&CACHE);
    if let Some(length) = length {
        unsafe { *seconds = length };
    }
    length.is_some()
}

/// # Safety
/// `folder` must be NUL-terminated.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn songcore_rs_level_set_length(folder: *const c_char, seconds: f32) {
    level::set_length(&CACHE, unsafe { path(folder) }, seconds);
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
