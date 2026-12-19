#pragma once

#include "custom-types/macros.hpp"
#include "../CustomJSONData.hpp"
#include "../Characteristics.hpp"
#include "CustomBeatmapLevel.hpp"

#include "GlobalNamespace/EnvironmentInfoSO.hpp"
#include "GlobalNamespace/ColorScheme.hpp"
#include "GlobalNamespace/BeatmapLevelColorSchemeSaveData.hpp"
#include "GlobalNamespace/SpriteAsyncLoader.hpp"
#include "GlobalNamespace/BeatmapCharacteristicCollection.hpp"
#include "GlobalNamespace/AdditionalContentModel.hpp"
#include "GlobalNamespace/EnvironmentsListModel.hpp"
#include "GlobalNamespace/ColorScheme.hpp"
#include "GlobalNamespace/FileSystemPreviewMediaData.hpp"
#include "GlobalNamespace/FileSystemBeatmapLevelData.hpp"
#include "GlobalNamespace/FileDifficultyBeatmap.hpp"
#include "GlobalNamespace/AudioClipAsyncLoader.hpp"
#include "BeatmapLevelSaveDataVersion4/BeatmapLevelSaveData.hpp"
#include "System/ValueTuple_2.hpp"
#include "System/ValueTuple_3.hpp"
#include "System/Collections/Generic/Dictionary_2.hpp"
#include <concepts>
#include <filesystem>

struct songcore_rs_loader;

DECLARE_CLASS_CODEGEN(SongCore::SongLoader, LevelLoader, System::Object) {
    DECLARE_CTOR(ctor, GlobalNamespace::SpriteAsyncLoader* spriteAsyncLoader, GlobalNamespace::BeatmapCharacteristicCollection* beatmapCharacteristicCollection, GlobalNamespace::IAdditionalContentModel* additionalContentModel, GlobalNamespace::EnvironmentsListModel* environmentsListModel, SongCore::Characteristics* characteristics);
    DECLARE_INSTANCE_FIELD_PRIVATE(GlobalNamespace::SpriteAsyncLoader*, _spriteAsyncLoader);
    DECLARE_INSTANCE_FIELD_PRIVATE(GlobalNamespace::BeatmapCharacteristicCollection*, _beatmapCharacteristicCollection);
    DECLARE_INSTANCE_FIELD_PRIVATE(GlobalNamespace::AdditionalContentModel*, _additionalContentModel);
    DECLARE_INSTANCE_FIELD_PRIVATE(GlobalNamespace::EnvironmentsListModel*, _environmentsListModel);
    DECLARE_INSTANCE_FIELD_PRIVATE(GlobalNamespace::AudioClipAsyncLoader*, _clipLoader);
    DECLARE_INSTANCE_FIELD_PRIVATE(SongCore::Characteristics*, _characteristics);

    // Implemented in Rust, and only take il2cpp types, so Rust mods can call them through
    // il2cpp. There they are overloads named like the C++ ones below, the quoted name here.
    // A null return means the level can't be loaded, the reason is logged.
    DECLARE_INSTANCE_METHOD_SPECIAL(SongCore::SongLoader::CustomBeatmapLevel*, LoadLevel, "LoadCustomBeatmapLevel", 0, StringW levelPath, bool wip);
    DECLARE_INSTANCE_METHOD_SPECIAL(SongCore::SongLoader::CustomBeatmapLevel*, LoadLevelV3, "LoadCustomBeatmapLevel", 0, StringW levelPath, bool wip, SongCore::CustomJSONData::CustomLevelInfoSaveDataV2* saveData);
    DECLARE_INSTANCE_METHOD_SPECIAL(SongCore::SongLoader::CustomBeatmapLevel*, LoadLevelV4, "LoadCustomBeatmapLevel", 0, StringW levelPath, bool wip, SongCore::CustomJSONData::CustomBeatmapLevelSaveDataV4* saveData);
    DECLARE_INSTANCE_METHOD_SPECIAL(SongCore::CustomJSONData::CustomLevelInfoSaveDataV2*, ReadSaveDataV3, "GetSaveDataFromV3", 0, StringW levelPath);
    DECLARE_INSTANCE_METHOD_SPECIAL(SongCore::CustomJSONData::CustomBeatmapLevelSaveDataV4*, ReadSaveDataV4, "GetSaveDataFromV4", 0, StringW levelPath);

    public:
        /// @brief loads the level in a folder, whichever version it is
        /// @param levelPath the path to the level folder
        /// @param wip is this a wip song
        /// @return loaded beatmap level, or nullptr if failed. its levelID contains the hash
        CustomBeatmapLevel* LoadCustomBeatmapLevel(StringW levelPath, bool wip) { return LoadLevel(levelPath, wip); }

        /// @brief loads the level in a folder using already read v3 savedata
        CustomBeatmapLevel* LoadCustomBeatmapLevel(StringW levelPath, bool wip, SongCore::CustomJSONData::CustomLevelInfoSaveDataV2* saveData) { return LoadLevelV3(levelPath, wip, saveData); }

        /// @brief loads the level in a folder using already read v4 savedata
        CustomBeatmapLevel* LoadCustomBeatmapLevel(StringW levelPath, bool wip, SongCore::CustomJSONData::CustomBeatmapLevelSaveDataV4* saveData) { return LoadLevelV4(levelPath, wip, saveData); }

        // These accept only a StringW, so that calls with a std::string still pick the path overload.

        /// @brief gets the v3 savedata from a level folder
        SongCore::CustomJSONData::CustomLevelInfoSaveDataV2* GetSaveDataFromV3(std::same_as<StringW> auto levelPath) { return ReadSaveDataV3(levelPath); }

        /// @brief gets the v4 savedata from a level folder
        SongCore::CustomJSONData::CustomBeatmapLevelSaveDataV4* GetSaveDataFromV4(std::same_as<StringW> auto levelPath) { return ReadSaveDataV4(levelPath); }

        /// @brief gets the v3 savedata from the path
        [[deprecated("Use GetSaveDataFromV3(StringW) instead")]]
        SongCore::CustomJSONData::CustomLevelInfoSaveDataV2* GetStandardSaveData(std::filesystem::path const& path);

        /// @brief gets the v3 savedata from the path
        [[deprecated("Use GetSaveDataFromV3(StringW) instead")]]
        SongCore::CustomJSONData::CustomLevelInfoSaveDataV2* GetSaveDataFromV3(std::filesystem::path const& path);

        /// @brief gets the v4 savedata from the path
        [[deprecated("Use GetSaveDataFromV4(StringW) instead")]]
        SongCore::CustomJSONData::CustomBeatmapLevelSaveDataV4* GetSaveDataFromV4(std::filesystem::path const& path);

        /// @brief Loads song at given path
        /// @param path the path to the song
        /// @param isWip is this a wip song
        /// @param saveData the level save data, for custom levels this is always a custom level info savedata
        /// @param outHash output for the hash of this level, might be unneeded though
        /// @return loaded beatmap level, or nullptr if failed
        [[deprecated("Use LoadCustomBeatmapLevel(StringW, bool) instead")]]
        CustomBeatmapLevel* LoadCustomBeatmapLevel(std::filesystem::path const& levelPath, bool wip, SongCore::CustomJSONData::CustomLevelInfoSaveDataV2* saveData, std::string& hashOut);

        /// @brief Loads song at given path
        /// @param path the path to the song
        /// @param isWip is this a wip song
        /// @param saveData the level save data, for v4 levels this is a CustomBeatmapLevelSaveDataV4
        /// @param outHash output for the hash of this level, might be unneeded though
        /// @return loaded beatmap level, or nullptr if failed
        [[deprecated("Use LoadCustomBeatmapLevel(StringW, bool) instead")]]
        CustomBeatmapLevel* LoadCustomBeatmapLevel(std::filesystem::path const& levelPath, bool wip, SongCore::CustomJSONData::CustomBeatmapLevelSaveDataV4* saveData, std::string& hashOut);

    private:
        friend class RuntimeSongLoader;

        /// @brief what the Rust loader needs from the game
        songcore_rs_loader RustLoader();

        using CharacteristicDifficultyPair = System::ValueTuple_2<GlobalNamespace::BeatmapCharacteristic, GlobalNamespace::BeatmapDifficulty>;
        using BeatmapBasicDataKey = System::ValueTuple_3<GlobalNamespace::GameplayType, GlobalNamespace::BeatmapCharacteristic, GlobalNamespace::BeatmapDifficulty>;
        using BeatmapBasicDataDict = System::Collections::Generic::Dictionary_2<BeatmapBasicDataKey, GlobalNamespace::BeatmapBasicData*>;
        using BeatmapLevelDataDict = System::Collections::Generic::Dictionary_2<CharacteristicDifficultyPair, GlobalNamespace::FileDifficultyBeatmap*>;

        /// @brief preview media data from filesystem
        GlobalNamespace::FileSystemPreviewMediaData* GetPreviewMediaData(std::filesystem::path const& levelPath, StringW coverImageFilename, StringW songFilename);

        /// @brief beatmap level data from filesystem & basic beatmap data from savedata
        std::pair<GlobalNamespace::FileSystemBeatmapLevelData*, BeatmapBasicDataDict*> GetBeatmapLevelAndBasicData(std::filesystem::path const& levelPath, std::string_view levelID, std::span<GlobalNamespace::EnvironmentName const> environmentNames, std::span<GlobalNamespace::ColorScheme* const> colorSchemes, CustomJSONData::CustomLevelInfoSaveDataV2* saveData);

        /// @brief beatmap level data from filesystem & basic beatmap data from savedata
        std::pair<GlobalNamespace::FileSystemBeatmapLevelData*, BeatmapBasicDataDict*> GetBeatmapLevelAndBasicData(std::filesystem::path const& levelPath, std::string_view levelID, CustomJSONData::CustomBeatmapLevelSaveDataV4* saveData);

        /// @brief gets the environment info for the environmentName and whether it's all directions or not
        GlobalNamespace::EnvironmentInfoSO* GetEnvironmentInfo(StringW environmentName, bool allDirections);

        /// @brief gets the environmentinfos for the environmentNames
        ArrayW<GlobalNamespace::EnvironmentInfoSO*> GetEnvironmentInfos(std::span<StringW const> environmentsNames);

        /// @brief creates the color schemes for the savedata
        ArrayW<GlobalNamespace::ColorScheme*> GetColorSchemes(std::span<GlobalNamespace::BeatmapLevelColorSchemeSaveData* const> colorSchemeDatas);

        /// @brief calculates the song duration by parsing the first characteristic, first difficulty for the last note and seeing the time on it
        static float GetLengthFromMap(std::filesystem::path const& levelPath, CustomJSONData::CustomLevelInfoSaveDataV2* saveData);

        /// @brief calculates the song duration by parsing the first characteristic, first difficulty for the last note and seeing the time on it
        static float GetLengthFromMap(std::filesystem::path const& levelPath, CustomJSONData::CustomBeatmapLevelSaveDataV4* saveData);
};
