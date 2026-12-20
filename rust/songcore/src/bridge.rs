//! The C++ that Rust calls, from `cpp/include/songcore_bridge.h`. Keep the two
//! in sync.

use std::ffi::c_char;
use std::os::unix::ffi::OsStrExt;
use std::path::Path;

use bs_cordl::BeatmapLevelSaveDataVersion4::BeatmapLevelSaveData;
use bs_cordl::GlobalNamespace::{
    BeatmapLevel, BeatmapLevelPack, BeatmapLevelsRepository, FileSystemBeatmapLevelData,
    FileSystemPreviewMediaData, IBeatmapLevelData, StandardLevelInfoSaveData,
};
use bs_cordl::UnityEngine::Sprite;
use bs_cordl::Zenject::DiContainer;
use quest_hook::libil2cpp::{Gc, Il2CppArray, Il2CppString};

use crate::loader::BasicData;
use crate::songs::RuntimeSongLoader;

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
    pub basic_data: Gc<BasicData>,
}

/// `sc_song`: a loaded level. Only valid while its path and level are.
#[repr(C)]
pub struct CSong {
    path: *const u8,
    path_length: usize,
    wip: bool,
    /// A `CustomBeatmapLevel`.
    level: Gc<BeatmapLevel>,
}

impl CSong {
    pub fn new(path: &Path, wip: bool, level: Gc<BeatmapLevel>) -> Self {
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
    // These return null after logging an error.
    pub fn sc_custom_save_data_v3(
        data: Gc<StandardLevelInfoSaveData>,
        json: Gc<Il2CppString>,
    ) -> Gc<StandardLevelInfoSaveData>;
    pub fn sc_custom_save_data_v4(
        data: Gc<BeatmapLevelSaveData>,
        json: Gc<Il2CppString>,
    ) -> Gc<BeatmapLevelSaveData>;
    pub fn sc_new_level(args: *const LevelArgs) -> Gc<BeatmapLevel>;
    /// A `CustomBeatmapLevel`'s `beatmapLevelData`; null if `level` is not one.
    pub fn sc_custom_level_data(level: Gc<BeatmapLevel>) -> Gc<IBeatmapLevelData>;

    // Startup. il2cpp, custom-types, BSML and the C++ hooks that are not in
    // `hooks` yet.
    pub fn sc_install();

    // What `owner`, a `RuntimeSongLoader`, has to do at each step. Those that
    // run events wait for the main thread to have run them.
    pub fn sc_songs_will_refresh(owner: Gc<RuntimeSongLoader>);
    pub fn sc_songs_found(owner: Gc<RuntimeSongLoader>, loaded: usize, total: usize);
    pub fn sc_song_loaded(owner: Gc<RuntimeSongLoader>);
    /// The refresh is done. `songs` is every level, with the WIP ones last.
    pub fn sc_songs_loaded(owner: Gc<RuntimeSongLoader>, songs: *const CSong, count: usize);
    pub fn sc_song_will_be_deleted(owner: Gc<RuntimeSongLoader>, song: *const CSong);
    pub fn sc_song_deleted(owner: Gc<RuntimeSongLoader>, song: *const CSong);

    // The loader's packs and repository, and what it is doing.
    pub fn sc_refresh_level_packs(owner: Gc<RuntimeSongLoader>);
    pub fn sc_custom_level_pack(owner: Gc<RuntimeSongLoader>) -> Gc<BeatmapLevelPack>;
    pub fn sc_custom_wip_level_pack(owner: Gc<RuntimeSongLoader>) -> Gc<BeatmapLevelPack>;
    pub fn sc_repository(owner: Gc<RuntimeSongLoader>) -> Gc<BeatmapLevelsRepository>;
    pub fn sc_are_songs_refreshing(owner: Gc<RuntimeSongLoader>) -> bool;
    pub fn sc_are_songs_loaded(owner: Gc<RuntimeSongLoader>) -> bool;
    pub fn sc_load_progress(owner: Gc<RuntimeSongLoader>) -> f32;

    // lapiz, see `zenject`. `location` is a `Lapiz::Zenject::Location`, and
    // `service` one of `zenject::Service`.
    pub fn sc_zenject_install(
        location: i32,
        install: extern "C" fn(context: *mut std::ffi::c_void, container: Gc<DiContainer>),
        context: *mut std::ffi::c_void,
    );
    pub fn sc_zenject_bind(container: Gc<DiContainer>, service: i32);

    // `BSML::MainThreadScheduler`, see `main_thread`.
    pub fn sc_main_thread_schedule(run: extern "C" fn(context: *mut std::ffi::c_void), context: *mut std::ffi::c_void);
    /// Whether the caller is on the thread that ran `sc_install`.
    pub fn sc_is_main_thread() -> bool;
    pub fn sc_main_thread_schedule_until(
        until: extern "C" fn(context: *mut std::ffi::c_void) -> bool,
        run: extern "C" fn(context: *mut std::ffi::c_void),
        context: *mut std::ffi::c_void,
    );

    /// `BSML::Lite::ArrayToSprite`. Null on failure, which only a broken BSML
    /// does.
    pub fn sc_sprite_from_array(data: *const u8, length: usize) -> Gc<Sprite>;
    /// `IconCache::GetIconForPath`, for the custom characteristic icons. Null
    /// without the service or when the file does not load.
    pub fn sc_icon_for_path(path: *const c_char) -> Gc<Sprite>;
}
