//! The C++ that Rust calls, from `cpp/include/songcore_bridge.h`. Keep the two
//! in sync.

use std::ffi::c_char;

use bs_cordl::BeatmapLevelSaveDataVersion4::BeatmapLevelSaveData;
use bs_cordl::GlobalNamespace::{
    FileSystemBeatmapLevelData, FileSystemPreviewMediaData, StandardLevelInfoSaveData,
};
use quest_hook::libil2cpp::{Gc, Il2CppArray, Il2CppObject, Il2CppString};

/// `sc_level_args`: what a `CustomBeatmapLevel` is made of.
#[repr(C)]
pub struct LevelArgs {
    /// NUL-terminated.
    pub folder: *const c_char,
    pub save_data_v2: Gc<StandardLevelInfoSaveData>,
    pub save_data_v4: Gc<BeatmapLevelSaveData>,
    pub level_data: Gc<FileSystemBeatmapLevelData>,
    pub id: Gc<Il2CppString>,
    pub song_name: Gc<Il2CppString>,
    pub song_sub_name: Gc<Il2CppString>,
    pub song_author: Gc<Il2CppString>,
    pub mappers: Gc<Il2CppArray<Gc<Il2CppString>>>,
    pub lighters: Gc<Il2CppArray<Gc<Il2CppString>>>,
    pub bpm: f32,
    pub loudness: f32,
    pub time_offset: f32,
    pub preview_start: f32,
    pub preview_duration: f32,
    pub duration: f32,
    pub preview: Gc<FileSystemPreviewMediaData>,
    /// The `BeatmapLevel` constructor's dictionary.
    pub basic_data: Gc<Il2CppObject>,
}

/// `sc_disabling_mod`
#[repr(C)]
pub struct CDisablingMod {
    pub mod_id: *const u8,
    pub mod_id_length: usize,
    pub reason: *const u8,
    pub reason_length: usize,
}

unsafe extern "C" {
    fn sc_log(level: i32, message: *const u8, length: usize);

    /// `object` must be null or a live il2cpp object.
    pub fn sc_is_custom_level_pack(object: *mut Il2CppObject) -> bool;
    /// Returns whether the override is active and sets `one_saber` if so.
    pub fn sc_one_saber_override(one_saber: *mut bool) -> bool;
    pub fn sc_note_spawn_lines(level_is_custom: *mut bool, show_lines: *mut bool);

    /// Looks up a characteristic by serialized name, custom ones included.
    pub fn sc_characteristic(
        characteristics: Gc<Il2CppObject>,
        name: *const u8,
        length: usize,
        value: *mut i32,
        rotates: *mut bool,
    ) -> bool;
    // These return null after logging an error.
    pub fn sc_custom_save_data_v3(
        data: Gc<StandardLevelInfoSaveData>,
        json: Gc<Il2CppString>,
    ) -> Gc<StandardLevelInfoSaveData>;
    pub fn sc_custom_save_data_v4(
        data: Gc<BeatmapLevelSaveData>,
        json: Gc<Il2CppString>,
    ) -> Gc<BeatmapLevelSaveData>;
    pub fn sc_new_level(args: *const LevelArgs) -> Gc<Il2CppObject>;

    // These update the copies the C++ API hands out, and run its events.
    pub fn sc_capability_changed(
        capability: *const u8,
        length: usize,
        sanitized: *const u8,
        sanitized_length: usize,
        registered: bool,
    );
    pub fn sc_play_button_changed(mods: *const CDisablingMod, count: usize);
}

pub fn log_info(message: &str) {
    unsafe { sc_log(0, message.as_ptr(), message.len()) }
}

pub fn log_warning(message: &str) {
    unsafe { sc_log(1, message.as_ptr(), message.len()) }
}

pub fn log_error(message: &str) {
    unsafe { sc_log(2, message.as_ptr(), message.len()) }
}
