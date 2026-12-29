//! The C++ that Rust calls, from `cpp/include/songcore_bridge.h`. Keep the two
//! in sync.

use bs_cordl::GlobalNamespace::{
    BeatmapBasicData, BeatmapLevel, BeatmapLevelPack, FileSystemPreviewMediaData, GameplayType,
};
use bs_cordl::System::Collections::Generic::Dictionary_2;
use bs_cordl::System::ValueTuple_3;
use bs_cordl::UnityEngine::Sprite;
use quest_hook::libil2cpp::{Gc, Il2CppArray, Il2CppString};

use crate::Str;
use crate::types::{Characteristic, Difficulty};

/// The key of `BeatmapLevel`'s basic data.
pub type BasicDataKey = ValueTuple_3<GameplayType, Characteristic, Difficulty>;

/// `sc_level_args`: what a `CustomBeatmapLevel` is made of. The C++ struct must have the same fields
/// in the same order.
#[repr(C)]
pub struct LevelArgs {
    pub folder: Str,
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
    pub basic_data: Gc<Dictionary_2<BasicDataKey, Gc<BeatmapBasicData>>>,
}

unsafe extern "C" {
    // Startup. il2cpp, custom-types and BSML.
    pub fn sc_install();

    // Making objects of SongCore's own classes. Null after logging an error.
    /// A `CustomBeatmapLevel`.
    pub fn sc_new_level(args: *const LevelArgs) -> Gc<BeatmapLevel>;
    /// A `CustomLevelPack` without levels.
    pub fn sc_new_level_pack(
        id: Gc<Il2CppString>,
        name: Gc<Il2CppString>,
        cover: Gc<Sprite>,
    ) -> Gc<BeatmapLevelPack>;

    // Decoding images, with BSML. Main thread. Null on failure.
    /// `BSML::Lite::ArrayToSprite`, for covers and characteristics.
    pub fn sc_sprite_from_array(data: *const u8, length: usize) -> Gc<Sprite>;
    /// `BSML::Utilities::LoadSpriteRaw`, for icons in the UI. It has another size.
    pub fn sc_icon_from_array(data: *const u8, length: usize) -> Gc<Sprite>;
}
