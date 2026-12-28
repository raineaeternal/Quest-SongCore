#pragma once

// The only C++ the Rust crates call into. Declared again in
// rust/songcore/src/bridge.rs; keep the two in sync.

#include <stddef.h>
#include <stdint.h>

#include "beatsaber-hook/api.hpp"
#include "beatsaber-hook/arrayw.hpp"
#include "beatsaber-hook/stringw.hpp"

#include "GlobalNamespace/BeatmapBasicData.hpp"
#include "GlobalNamespace/BeatmapCharacteristic.hpp"
#include "GlobalNamespace/BeatmapDifficulty.hpp"
#include "GlobalNamespace/BeatmapLevel.hpp"
#include "GlobalNamespace/BeatmapLevelPack.hpp"
#include "GlobalNamespace/FileSystemPreviewMediaData.hpp"
#include "GlobalNamespace/GameplayType.hpp"
#include "System/Collections/Generic/Dictionary_2.hpp"
#include "System/ValueTuple_3.hpp"
#include "UnityEngine/Sprite.hpp"

#include "common.h"

namespace SongCore::SongLoader {
class CustomBeatmapLevel;
}

/// The dictionary the BeatmapLevel constructor takes.
using sc_basic_data = System::Collections::Generic::Dictionary_2<
    System::ValueTuple_3<GlobalNamespace::GameplayType, GlobalNamespace::BeatmapCharacteristic, GlobalNamespace::BeatmapDifficulty>,
    GlobalNamespace::BeatmapBasicData*>;

// What a CustomBeatmapLevel is made of. LevelArgs in rust/songcore/src/bridge.rs must have the same
// fields in the same order.
struct sc_level_args {
    SongCoreStr folder;
    StringW id;
    StringW song_name;
    StringW song_sub_name;
    StringW song_author;
    ArrayW<StringW> mappers;
    ArrayW<StringW> lighters;
    float bpm;
    float loudness;
    float time_offset;
    float preview_start;
    float preview_duration;
    float duration;
    GlobalNamespace::FileSystemPreviewMediaData* preview;
    sc_basic_data* basic_data;
};

extern "C" {
// Startup: il2cpp helpers, custom-types registration and BSML.
void sc_install() noexcept;

// Making objects of SongCore's own classes. Null after logging an error.
// A CustomBeatmapLevel.
SongCore::SongLoader::CustomBeatmapLevel* sc_new_level(sc_level_args const* args);
// A CustomLevelPack without levels.
GlobalNamespace::BeatmapLevelPack* sc_new_level_pack(StringW id, StringW name, UnityEngine::Sprite* cover);

// Decoding images, with BSML. Main thread. Null on failure.
// BSML::Lite::ArrayToSprite, for covers and characteristics.
UnityEngine::Sprite* sc_sprite_from_array(uint8_t const* data, size_t length);
// BSML::Utilities::LoadSpriteRaw, for icons in the UI. It has another size.
UnityEngine::Sprite* sc_icon_from_array(uint8_t const* data, size_t length);
}
