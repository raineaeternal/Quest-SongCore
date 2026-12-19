#include "songcore_bridge.h"

#include "Characteristics.hpp"
#include "SongLoader/CustomBeatmapLevel.hpp"
#include "SongLoader/CustomLevelPack.hpp"
#include "SongLoader/SaveDataFactory.hpp"
#include "GlobalNamespace/FileSystemBeatmapLevelData.hpp"
#include "GlobalNamespace/FileSystemPreviewMediaData.hpp"
#include "logging.hpp"

#include <string_view>

extern bool OneSaberOverrideActive;
extern bool OneSaberOverrideForceOneSaber;
extern bool NoteSpawnLinesOverrideLevelIsCustom;
extern bool NoteSpawnLinesOverrideShowLines;

using namespace SongCore::CustomJSONData;
using SongCore::SongLoader::CustomBeatmapLevel;

// An exception must not unwind into Rust, which aborts.
template <typename F>
static auto Guard(char const* what, F&& function) -> decltype(function()) {
    try {
        return function();
    } catch (std::exception const& e) {
        ERROR("{} failed: {}", what, e.what());
    } catch (...) {
        ERROR("{} failed with an unknown error", what);
    }
    return {};
}

extern "C" {
void sc_log(int32_t level, char const* message, size_t length) {
    std::string_view text(message, length);
    if (level >= 2) ERROR("{}", text);
    else if (level == 1) WARNING("{}", text);
    else INFO("{}", text);
}

bool sc_is_custom_level_pack(Il2CppObject* object) {
    auto klass = i2c::class_of<SongCore::SongLoader::CustomLevelPack*>();
    return object && klass && i2c::functions::class_is_assignable_from(klass, object->klass);
}

bool sc_one_saber_override(bool* one_saber) {
    if (OneSaberOverrideActive) *one_saber = OneSaberOverrideForceOneSaber;
    return OneSaberOverrideActive;
}

void sc_note_spawn_lines(bool* level_is_custom, bool* show_lines) {
    *level_is_custom = NoteSpawnLinesOverrideLevelIsCustom;
    *show_lines = NoteSpawnLinesOverrideShowLines;
}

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
}
