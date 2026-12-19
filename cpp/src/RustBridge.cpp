// The C++ that Rust calls because it builds or reads SongCore's own custom
// types, which cannot cross the FFI. Anything Rust can do or own itself, it
// does: see overrides.rs and the class check in hooks/level_packs.rs.

#include "songcore_bridge.h"

#include "Characteristics.hpp"
#include "SongLoader/CustomBeatmapLevel.hpp"
#include "SongLoader/SaveDataFactory.hpp"
#include "GlobalNamespace/FileSystemBeatmapLevelData.hpp"
#include "GlobalNamespace/FileSystemPreviewMediaData.hpp"
#include "Utils/Guard.hpp"

#include <string_view>

using namespace SongCore::CustomJSONData;
using SongCore::SongLoader::CustomBeatmapLevel;

extern "C" {
bool sc_characteristic(void* characteristics, char const* name, size_t length, int32_t* value, bool* rotates) {
    return Guard("Looking up a characteristic", [&] {
        auto info = static_cast<SongCore::Characteristics*>(characteristics)->GetCharacteristicBySerializedName({name, length});
        if (!info) return false;
        *value = info->sortingOrder;
        *rotates = info->containsRotationEvents;
        return true;
    });
}

void* sc_custom_save_data_v3(void* data, Il2CppString* json) {
    return Guard("Reading custom level info v2", [&]() -> void* {
        return SaveDataFactory::Create(static_cast<GlobalNamespace::StandardLevelInfoSaveData*>(data), StringW(json));
    });
}

void* sc_custom_save_data_v4(void* data, Il2CppString* json) {
    return Guard("Reading custom level info v4", [&]() -> void* {
        return SaveDataFactory::Create(static_cast<BeatmapLevelSaveDataVersion4::BeatmapLevelSaveData*>(data), StringW(json));
    });
}

void* sc_new_level(sc_level_args const* args) {
    return Guard("Creating a level", [&]() -> void* {
        return CustomBeatmapLevel::New(
            args->folder,
            static_cast<CustomLevelInfoSaveDataV2*>(args->save_data_v2),
            static_cast<CustomBeatmapLevelSaveDataV4*>(args->save_data_v4),
            static_cast<GlobalNamespace::FileSystemBeatmapLevelData*>(args->level_data)->i___GlobalNamespace__IBeatmapLevelData(),
            false,
            args->id,
            args->song_name,
            args->song_sub_name,
            args->song_author,
            ArrayW<StringW>(args->mappers),
            ArrayW<StringW>(args->lighters),
            args->bpm,
            args->loudness,
            args->time_offset,
            args->preview_start,
            args->preview_duration,
            args->duration,
            GlobalNamespace::PlayerSensitivityFlag::Safe,
            static_cast<GlobalNamespace::FileSystemPreviewMediaData*>(args->preview)->i___GlobalNamespace__IPreviewMediaData(),
            static_cast<System::Collections::Generic::Dictionary_2<
                System::ValueTuple_3<GlobalNamespace::GameplayType, GlobalNamespace::BeatmapCharacteristic, GlobalNamespace::BeatmapDifficulty>,
                GlobalNamespace::BeatmapBasicData*>*>(args->basic_data)
        );
    });
}

void* sc_custom_level_data(void* level) {
    return Guard("Reading a custom level's data", [&]() -> void* {
        auto custom = i2c::try_cast<CustomBeatmapLevel*>(static_cast<Il2CppObject*>(level));
        return custom ? custom->beatmapLevelData : nullptr;
    });
}
}
