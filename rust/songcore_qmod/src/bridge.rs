//! The C++ that Rust calls, from `cpp/include/songcore_bridge.h`. Keep the two
//! in sync.

use std::ffi::c_char;
use std::os::unix::ffi::OsStrExt;
use std::path::Path;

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

/// `sc_song`: a loaded level. Only valid while its path and level are.
#[repr(C)]
pub struct CSong {
    path: *const u8,
    path_length: usize,
    wip: bool,
    /// A `CustomBeatmapLevel`.
    level: Gc<Il2CppObject>,
}

impl CSong {
    pub fn new(path: &Path, wip: bool, level: Gc<Il2CppObject>) -> Self {
        let path = path.as_os_str().as_bytes();
        CSong {
            path: path.as_ptr(),
            path_length: path.len(),
            wip,
            level,
        }
    }
}

unsafe extern "C" {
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

    // Startup, in this order.
    pub fn sc_install();
    pub fn sc_install_ui();

    // What `owner`, a `RuntimeSongLoader`, has to do at each step. Those that
    // run events wait for the main thread to have run them.
    pub fn sc_songs_will_refresh(owner: Gc<Il2CppObject>);
    pub fn sc_songs_found(owner: Gc<Il2CppObject>, loaded: usize, total: usize);
    pub fn sc_song_loaded(owner: Gc<Il2CppObject>);
    pub fn sc_songs_loaded(owner: Gc<Il2CppObject>, songs: *const CSong, count: usize);
    pub fn sc_song_will_be_deleted(owner: Gc<Il2CppObject>, song: *const CSong);
    pub fn sc_song_deleted(owner: Gc<Il2CppObject>, song: *const CSong);
}
