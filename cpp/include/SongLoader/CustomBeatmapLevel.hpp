#pragma once

#include "custom-types/macros.hpp"
#include "GlobalNamespace/BeatmapLevel.hpp"
#include "GlobalNamespace/BeatmapCharacteristicSO.hpp"
#include "System/ValueTuple_3.hpp"

#include <string>
#include <string_view>

// type which is basically a beatmaplevel but one made by songcore, helps with identification.
// Rust has what the level's Info.dat says, see songcore_rs_level_details_of.
DECLARE_CLASS_CODEGEN(SongCore::SongLoader, CustomBeatmapLevel, GlobalNamespace::BeatmapLevel) {
    DECLARE_CTOR(ctor,
    bool hasPrecalculatedData, ::StringW levelID, ::StringW songName,
    ::StringW songSubName, ::StringW songAuthorName,
    ::ArrayW<::StringW> allMappers, ::ArrayW<::StringW> allLighters,
    float_t beatsPerMinute, float_t integratedLufs, float_t songTimeOffset,
    float_t previewStartTime, float_t previewDuration, float_t songDuration,
    ::GlobalNamespace::PlayerSensitivityFlag contentRating,
    ::GlobalNamespace::IPreviewMediaData *previewMediaData,
    ::System::Collections::Generic::Dictionary_2<
        ::System::ValueTuple_3<::GlobalNamespace::GameplayType, ::GlobalNamespace::BeatmapCharacteristic,
                               ::GlobalNamespace::BeatmapDifficulty>,
        ::GlobalNamespace::BeatmapBasicData *> *beatmapBasicData
    );
    // Frees the path when the level is collected. custom-types only runs the C++ destructor of a
    // class that declares this.
    DECLARE_SIMPLE_DTOR();

    public:
        /// @brief path to the custom level
        std::string_view get_customLevelPath() const { return _customLevelPath; }
        __declspec(property(get=get_customLevelPath)) std::string_view customLevelPath;

        static CustomBeatmapLevel* New(
            std::string_view customLevelPath,
            // BeatmapLevelData args
            bool hasPrecalculatedData,
            ::StringW levelID,
            ::StringW songName,
            ::StringW songSubName,
            ::StringW songAuthorName,
            ::ArrayW<::StringW> allMappers,
            ::ArrayW<::StringW> allLighters,
            float_t beatsPerMinute,
            float_t integratedLufs,
            float_t songTimeOffset,
            float_t previewStartTime,
            float_t previewDuration,
            float_t songDuration,
            ::GlobalNamespace::PlayerSensitivityFlag contentRating,
            ::GlobalNamespace::IPreviewMediaData* previewMediaData,
            ::System::Collections::Generic::Dictionary_2<::System::ValueTuple_3<GlobalNamespace::GameplayType, GlobalNamespace::BeatmapCharacteristic, ::GlobalNamespace::BeatmapDifficulty>, ::GlobalNamespace::BeatmapBasicData*>* beatmapBasicData
        );
    private:
        std::string _customLevelPath;
};
