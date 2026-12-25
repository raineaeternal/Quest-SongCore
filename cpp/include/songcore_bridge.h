#pragma once

// The only C++ the Rust crates call into. Declared again in
// rust/songcore/src/bridge.rs; keep the two in sync. The same pointers cross,
// named there by the bs_cordl types and, for SongCore's own classes, by Rust's
// own description of them.

#include <stdbool.h>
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
#include "GlobalNamespace/BeatmapLevelsRepository.hpp"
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

// What a CustomBeatmapLevel is made of.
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
// What only C++ can do, because it works with SongCore's own custom types.

// Null after logging an error.
SongCore::SongLoader::CustomBeatmapLevel* sc_new_level(sc_level_args const* args);

// Startup: il2cpp helpers, custom-types registration and BSML.
void sc_install() noexcept;

// The level packs and their repositories. Main thread.
// A CustomLevelPack without levels. Null after logging an error.
GlobalNamespace::BeatmapLevelPack* sc_new_level_pack(StringW id, StringW name, UnityEngine::Sprite* cover);
// An empty CustomBeatmapLevelsRepository. Null after logging an error.
GlobalNamespace::BeatmapLevelsRepository* sc_new_repository();
// These need a CustomBeatmapLevelsRepository, which the game's own is too, see
// Hooks/SongLoadingHooks.cpp. The game sees added and removed packs after
// sc_repository_update.
void sc_repository_add(GlobalNamespace::BeatmapLevelsRepository* repository, GlobalNamespace::BeatmapLevelPack* pack);
void sc_repository_remove(GlobalNamespace::BeatmapLevelsRepository* repository, GlobalNamespace::BeatmapLevelPack* pack);
void sc_repository_clear(GlobalNamespace::BeatmapLevelsRepository* repository);
void sc_repository_update(GlobalNamespace::BeatmapLevelsRepository* repository);

// BSML::Lite::ArrayToSprite. Null on failure.
UnityEngine::Sprite* sc_sprite_from_array(uint8_t const* data, size_t length);

// IconCache::GetIconForPath, so Rust hooks get the custom characteristic icons.
// Null without the service or when the file does not load.
UnityEngine::Sprite* sc_icon_for_path(char const* path);
}
