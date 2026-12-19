//! C ABI declared in `cpp/include/songcore_rs.h`. Keep the two in sync.

use std::ffi::{CStr, OsStr, c_char};
use std::fs::File;
use std::os::unix::ffi::OsStrExt;
use std::path::Path;

use crate::audio::{self, ScanError};
use crate::beatmap::BeatmapSource;
use crate::hash;

type MissingFile = extern "C" fn(path: *const u8, len: usize);

#[repr(C)]
pub struct SongcoreDifficultyFiles {
    beatmap: *const c_char,
    lightshow: *const c_char,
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
/// `ptr` must be valid for `len` reads, or `len` must be 0.
unsafe fn slice<'a, T>(ptr: *const T, len: usize) -> &'a [T] {
    if len == 0 {
        return &[];
    }
    unsafe { std::slice::from_raw_parts(ptr, len) }
}

/// # Safety
/// `out` must be valid for 41 writes.
unsafe fn write_hash(hash: Option<String>, out: *mut c_char) -> bool {
    let Some(hash) = hash else {
        return false;
    };
    unsafe {
        std::ptr::copy_nonoverlapping(hash.as_ptr().cast(), out, hash.len());
        *out.add(hash.len()) = 0;
    }
    true
}

fn report(callback: MissingFile) -> impl FnMut(&Path) {
    move |path| {
        let path = path.as_os_str().as_bytes();
        callback(path.as_ptr(), path.len());
    }
}

/// # Safety
/// All strings must be NUL-terminated, `beatmaps` must hold `count` entries and
/// `out` must have room for 41 bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn songcore_rs_hash_v2(
    level: *const c_char,
    beatmaps: *const *const c_char,
    count: usize,
    missing: MissingFile,
    out: *mut c_char,
) -> bool {
    unsafe {
        let level = BeatmapSource::Directory(path(level).to_owned());
        let beatmaps = slice(beatmaps, count).iter().map(|&name| path(name));
        write_hash(hash::hash_v2(&level, beatmaps, report(missing)), out)
    }
}

/// # Safety
/// As `songcore_rs_hash_v2`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn songcore_rs_hash_v4(
    level: *const c_char,
    audio: *const c_char,
    difficulties: *const SongcoreDifficultyFiles,
    count: usize,
    missing: MissingFile,
    out: *mut c_char,
) -> bool {
    unsafe {
        let level = BeatmapSource::Directory(path(level).to_owned());
        let difficulties = slice(difficulties, count)
            .iter()
            .map(|d| hash::DifficultyFiles {
                beatmap: path(d.beatmap),
                lightshow: path(d.lightshow),
            });
        write_hash(
            hash::hash_v4(&level, path(audio), difficulties, report(missing)),
            out,
        )
    }
}

/// Returns 0 and sets `seconds` on success, otherwise a `ScanError` value.
///
/// # Safety
/// `file` must be NUL-terminated and `seconds` writable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn songcore_rs_ogg_length(file: *const c_char, seconds: *mut f32) -> i32 {
    let length = File::open(unsafe { path(file) })
        .map_err(|_| ScanError::FileNotFound)
        .and_then(|mut file| audio::ogg_vorbis_length(&mut file));
    match length {
        Ok(length) => {
            unsafe { *seconds = length };
            0
        }
        Err(error) => error as i32,
    }
}

/// # Safety
/// `file` must be NUL-terminated.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn songcore_rs_wav_length(file: *const c_char) -> f32 {
    match File::open(unsafe { path(file) }) {
        Ok(mut file) => audio::wav_riff_length(&mut file),
        // The C++ reads a zeroed header, which is not RIFF.
        Err(_) => -1.0,
    }
}
