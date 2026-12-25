//! The C++ that Rust calls, from `cpp/include/songcore_bridge.h`. Keep the two
//! in sync.

use std::ffi::c_char;

use bs_cordl::BeatmapLevelSaveDataVersion4::BeatmapLevelSaveData;
use bs_cordl::GlobalNamespace::{
    BeatmapLevel, BeatmapLevelPack, BeatmapLevelsRepository, FileSystemBeatmapLevelData,
    FileSystemPreviewMediaData, IBeatmapLevelData, StandardLevelInfoSaveData,
};
use bs_cordl::UnityEngine::Sprite;
use quest_hook::libil2cpp::{Gc, Il2CppArray, Il2CppString};

use crate::level_objects::BasicData;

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

    // The level packs and their repositories. Main thread.
    /// A `CustomLevelPack` without levels. Null after logging an error.
    pub fn sc_new_level_pack(
        id: Gc<Il2CppString>,
        name: Gc<Il2CppString>,
        cover: Gc<Sprite>,
    ) -> Gc<BeatmapLevelPack>;
    /// An empty `CustomBeatmapLevelsRepository`. Null after logging an error.
    pub fn sc_new_repository() -> Gc<BeatmapLevelsRepository>;
    // These need a `CustomBeatmapLevelsRepository`, which the game's own is too.
    // The game sees added and removed packs after `sc_repository_update`.
    pub fn sc_repository_add(
        repository: Gc<BeatmapLevelsRepository>,
        pack: Gc<BeatmapLevelPack>,
    );
    pub fn sc_repository_remove(
        repository: Gc<BeatmapLevelsRepository>,
        pack: Gc<BeatmapLevelPack>,
    );
    pub fn sc_repository_clear(repository: Gc<BeatmapLevelsRepository>);
    pub fn sc_repository_update(repository: Gc<BeatmapLevelsRepository>);

    /// `BSML::Lite::ArrayToSprite`. Null on failure, which only a broken BSML
    /// does.
    pub fn sc_sprite_from_array(data: *const u8, length: usize) -> Gc<Sprite>;
    /// `IconCache::GetIconForPath`, for the custom characteristic icons. Null
    /// without the service or when the file does not load.
    pub fn sc_icon_for_path(path: *const c_char) -> Gc<Sprite>;
}
