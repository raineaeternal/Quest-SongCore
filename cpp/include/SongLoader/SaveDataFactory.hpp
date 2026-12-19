#pragma once

#include "CustomJSONData.hpp"

namespace SongCore::CustomJSONData {
    /// @brief attaches the custom JSON data of an info.dat to the game's save data.
    /// Stays in C++ because the custom types hold rapidjson values.
    struct SaveDataFactory {
        /// @return nullptr if the data is unusable
        static CustomLevelInfoSaveDataV2* Create(GlobalNamespace::StandardLevelInfoSaveData* saveData, std::u16string_view json);

        /// @return nullptr if the data is unusable
        static CustomBeatmapLevelSaveDataV4* Create(BeatmapLevelSaveDataVersion4::BeatmapLevelSaveData* saveData, std::u16string_view json);
    };
}
