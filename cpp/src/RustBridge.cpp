// The C++ that Rust calls because it needs BSML or SongCore's own
// custom types, which cannot cross the FFI. Anything Rust can do or own
// itself, it does: see overrides.rs and the class check in hooks/level_packs.rs.

#include "songcore_bridge.h"

#include "SongLoader/CustomBeatmapLevel.hpp"
#include "SongLoader/CustomBeatmapLevelsRepository.hpp"
#include "SongLoader/CustomLevelPack.hpp"
#include "SongLoader/SaveDataFactory.hpp"
#include "UI/IconCache.hpp"
#include "Utils/Guard.hpp"
#include "hooking.hpp"
#include "logging.hpp"

#include "beatsaber-hook/api.hpp"
#include "custom-types/register.hpp"
#include "bsml/BSML.hpp"
#include "bsml/BSML-Lite/Creation/Image.hpp"

#include <cstring>
#include <ctime>
#include <string_view>

using namespace SongCore::CustomJSONData;
using SongCore::SongLoader::CustomBeatmapLevel;
using SongCore::SongLoader::CustomBeatmapLevelsRepository;
using SongCore::SongLoader::CustomLevelPack;

extern "C" {
CustomLevelInfoSaveDataV2* sc_custom_save_data_v3(GlobalNamespace::StandardLevelInfoSaveData* data, StringW json) {
    return Guard("Reading custom level info v2", [&] {
        return SaveDataFactory::Create(data, json);
    });
}

CustomBeatmapLevelSaveDataV4* sc_custom_save_data_v4(BeatmapLevelSaveDataVersion4::BeatmapLevelSaveData* data, StringW json) {
    return Guard("Reading custom level info v4", [&] {
        return SaveDataFactory::Create(data, json);
    });
}

CustomBeatmapLevel* sc_new_level(sc_level_args const* args) {
    return Guard("Creating a level", [&] {
        return CustomBeatmapLevel::New(
            args->folder,
            args->save_data_v2,
            args->save_data_v4,
            args->level_data->i___GlobalNamespace__IBeatmapLevelData(),
            false,
            args->id,
            args->song_name,
            args->song_sub_name,
            args->song_author,
            args->mappers,
            args->lighters,
            args->bpm,
            args->loudness,
            args->time_offset,
            args->preview_start,
            args->preview_duration,
            args->duration,
            GlobalNamespace::PlayerSensitivityFlag::Safe,
            args->preview->i___GlobalNamespace__IPreviewMediaData(),
            args->basic_data
        );
    });
}

GlobalNamespace::IBeatmapLevelData* sc_custom_level_data(GlobalNamespace::BeatmapLevel* level) {
    return Guard("Reading a custom level's data", [&]() -> GlobalNamespace::IBeatmapLevelData* {
        auto custom = i2c::try_cast<CustomBeatmapLevel*>(level);
        return custom ? custom->beatmapLevelData : nullptr;
    });
}

GlobalNamespace::BeatmapLevelPack* sc_new_level_pack(StringW id, StringW name, UnityEngine::Sprite* cover) {
    return Guard("Creating a level pack", [&]() -> GlobalNamespace::BeatmapLevelPack* {
        return CustomLevelPack::New_ctor(id, name, cover);
    });
}

GlobalNamespace::BeatmapLevelsRepository* sc_new_repository() {
    return Guard("Creating a levels repository", []() -> GlobalNamespace::BeatmapLevelsRepository* {
        return CustomBeatmapLevelsRepository::New_ctor();
    });
}

void sc_repository_add(GlobalNamespace::BeatmapLevelsRepository* repository, GlobalNamespace::BeatmapLevelPack* pack) {
    Guard("Adding a level pack", [&] { i2c::cast<CustomBeatmapLevelsRepository*>(repository)->AddLevelPack(pack); });
}

void sc_repository_remove(GlobalNamespace::BeatmapLevelsRepository* repository, GlobalNamespace::BeatmapLevelPack* pack) {
    Guard("Removing a level pack", [&] { i2c::cast<CustomBeatmapLevelsRepository*>(repository)->RemoveLevelPack(pack); });
}

void sc_repository_clear(GlobalNamespace::BeatmapLevelsRepository* repository) {
    Guard("Clearing the level packs", [&] { i2c::cast<CustomBeatmapLevelsRepository*>(repository)->ClearLevelPacks(); });
}

void sc_repository_update(GlobalNamespace::BeatmapLevelsRepository* repository) {
    Guard("Updating the level packs", [&] { i2c::cast<CustomBeatmapLevelsRepository*>(repository)->FixBackingDictionaries(); });
}

void sc_install() noexcept {
    i2c::functions::initialize();

    srand(time(nullptr));
    custom_types::Register::AutoRegister();
    BSML::Init();
    Hooks::InstallHooks();
}

}

extern "C" {
UnityEngine::Sprite* sc_sprite_from_array(uint8_t const* data, size_t length) {
    ArrayW<uint8_t> array(length);
    if (length) std::memcpy(array.begin(), data, length);
    return BSML::Lite::ArrayToSprite(array);
}

UnityEngine::Sprite* sc_icon_for_path(char const* path) {
    auto cache = SongCore::UI::IconCache::get_instance();
    if (!cache || !path) return nullptr;
    return cache->GetIconForPath(path);
}
}
