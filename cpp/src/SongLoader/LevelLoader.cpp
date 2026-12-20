// The deprecated functions here are a frozen copy of the Rust loader, kept so
// mods built against them still work. Change rust/songcore/src/loader.rs
// instead.
#include "SongLoader/LevelLoader.hpp"
#include "SongLoader/SaveDataFactory.hpp"
#include "BeatmapLevelSaveDataVersion4/AudioSaveData.hpp"
#include "BeatmapLevelSaveDataVersion4/BeatmapLevelSaveData.hpp"
#include "CustomJSONData.hpp"
#include "GlobalNamespace/ColorScheme.hpp"
#include "SongLoader/RuntimeSongLoader.hpp"
#include "UnityEngine/Color.hpp"
#include "logging.hpp"
#include "songcore_rs.h"

#include "bsml/Helpers/utilities.hpp"
#include "GlobalNamespace/BeatmapDifficultySerializedMethods.hpp"
#include "GlobalNamespace/BeatmapCharacteristicSO.hpp"
#include "GlobalNamespace/BeatmapCharacteristicExtensions.hpp"
#include "GlobalNamespace/BeatmapLevelColorSchemeSaveData.hpp"
#include "GlobalNamespace/PlayerSaveData.hpp"
#include "GlobalNamespace/EnvironmentName.hpp"
#include "GlobalNamespace/BeatmapBasicData.hpp"
#include "GlobalNamespace/BpmTimeProcessor.hpp"
#include "UnityEngine/JsonUtility.hpp"
#include "BeatmapSaveDataVersion3/BeatmapSaveData.hpp"
#include "BeatmapSaveDataVersion3/BeatmapSaveDataItem.hpp"
#include "BeatmapSaveDataVersion4/BeatmapSaveData.hpp"
#include "BeatmapSaveDataVersion4/LightshowSaveData.hpp"
#include "BeatmapSaveDataVersion4/BeatIndex.hpp"
#include "BeatmapSaveDataVersion4/BeatmapBeatIndex.hpp"
#include "BeatmapLevelSaveDataVersion4/AudioSaveData.hpp"
#include "Newtonsoft/Json/JsonConvert.hpp"
#include "utf8.h"
#include <array>
#include <cmath>
#include <exception>
#include <filesystem>
#include <fmt/core.h>
#include <fmt/ranges.h>
#include "beatsaber-hook/rapidjson/include/rapidjson/error/en.h"

#include <limits>
#include <stdexcept>

DEFINE_TYPE(SongCore::SongLoader, LevelLoader);

namespace SongCore::SongLoader {
    // Receives text from songcore_rs_read_text and songcore_rs_read_info.
    static void StoreText(void* context, char16_t const* text, size_t length) {
        static_cast<std::u16string*>(context)->assign(text, length);
    }

    // Empty if the file can't be read.
    static std::u16string ReadText(std::filesystem::path const& path) {
        std::u16string text;
        songcore_rs_read_text(path.c_str(), StoreText, &text);
        return text;
    }

    // Owns the filenames from a savedata that Rust works with.
    class LevelFiles {
    public:
        LevelFiles(std::filesystem::path const& levelPath, CustomJSONData::CustomLevelInfoSaveDataV2* saveData) :
            folder(levelPath), song(saveData->songFilename), cover(saveData->coverImageFilename) {
            for (auto set : saveData->difficultyBeatmapSets) {
                if (!set || !set->difficultyBeatmaps) continue;
                for (auto diff : set->difficultyBeatmaps) Add(diff->beatmapFilename, nullptr);
            }
            Finish();
        }

        LevelFiles(std::filesystem::path const& levelPath, CustomJSONData::CustomBeatmapLevelSaveDataV4* saveData) :
            folder(levelPath), song(saveData->audio.songFilename), cover(saveData->coverImageFilename), audioData(std::string(saveData->audio.audioDataFilename)) {
            for (auto diff : saveData->difficultyBeatmaps) {
                if (diff) Add(diff->beatmapDataFilename, diff->lightshowDataFilename);
            }
            Finish();
        }

        LevelFiles(LevelFiles const&) = delete;

        bool Verify() const { return songcore_rs_level_verify(&files); }

        std::optional<std::string> Hash() const {
            char hash[41];
            if (!songcore_rs_level_hash(&files, hash)) return std::nullopt;
            return hash;
        }

        /// @brief nullopt if the length has to come from the map
        std::optional<float> Length() const {
            float seconds;
            if (!songcore_rs_level_length(&files, &seconds)) return std::nullopt;
            return seconds;
        }

    private:
        std::string folder, song, cover;
        std::optional<std::string> audioData;
        std::vector<std::pair<std::string, std::string>> names;
        std::vector<songcore_rs_difficulty_files> difficulties;
        songcore_rs_level_files files;

        void Add(StringW beatmap, StringW lightshow) {
            names.emplace_back(beatmap ? std::string(beatmap) : std::string(), lightshow ? std::string(lightshow) : std::string());
        }

        // The pointers are only stable once every name has been added.
        void Finish() {
            for (auto const& [beatmap, lightshow] : names) difficulties.push_back({beatmap.c_str(), lightshow.c_str()});
            files = {folder.c_str(), song.c_str(), cover.c_str(), audioData ? audioData->c_str() : nullptr, difficulties.data(), difficulties.size()};
        }
    };

    void LevelLoader::ctor(GlobalNamespace::SpriteAsyncLoader* spriteAsyncLoader, GlobalNamespace::BeatmapCharacteristicCollection* beatmapCharacteristicCollection, GlobalNamespace::IAdditionalContentModel* additionalContentModel, GlobalNamespace::EnvironmentsListModel* environmentsListModel, GlobalNamespace::AppStaticSettingsSO* appStaticSettings) {
        INVOKE_CTOR();
        _spriteAsyncLoader = spriteAsyncLoader;
        _beatmapCharacteristicCollection = beatmapCharacteristicCollection;
        _additionalContentModel = i2c::try_cast<GlobalNamespace::AdditionalContentModel*>(additionalContentModel);
        _environmentsListModel = environmentsListModel;
        _clipLoader = GlobalNamespace::AudioClipAsyncLoader::CreateDefault();
        // Rust owns the characteristics, see rust/songcore/src/characteristics.rs.
        songcore_rs_characteristics_init(beatmapCharacteristicCollection, appStaticSettings);
    }

    songcore_rs_loader LevelLoader::RustLoader() {
        return {_spriteAsyncLoader, _clipLoader, _environmentsListModel};
    }

    CustomBeatmapLevel* LevelLoader::LoadLevel(StringW levelPath, bool wip) {
        auto loader = RustLoader();
        return static_cast<CustomBeatmapLevel*>(songcore_rs_load_level(&loader, std::string(levelPath).c_str(), wip));
    }

    CustomBeatmapLevel* LevelLoader::LoadLevelV3(StringW levelPath, bool wip, CustomJSONData::CustomLevelInfoSaveDataV2* saveData) {
        auto loader = RustLoader();
        return static_cast<CustomBeatmapLevel*>(songcore_rs_load_level_v3(&loader, std::string(levelPath).c_str(), wip, saveData));
    }

    CustomBeatmapLevel* LevelLoader::LoadLevelV4(StringW levelPath, bool wip, CustomJSONData::CustomBeatmapLevelSaveDataV4* saveData) {
        auto loader = RustLoader();
        return static_cast<CustomBeatmapLevel*>(songcore_rs_load_level_v4(&loader, std::string(levelPath).c_str(), wip, saveData));
    }

    CustomJSONData::CustomLevelInfoSaveDataV2* LevelLoader::ReadSaveDataV3(StringW levelPath) {
        return static_cast<CustomJSONData::CustomLevelInfoSaveDataV2*>(songcore_rs_save_data_v3(std::string(levelPath).c_str()));
    }

    CustomJSONData::CustomBeatmapLevelSaveDataV4* LevelLoader::ReadSaveDataV4(StringW levelPath) {
        return static_cast<CustomJSONData::CustomBeatmapLevelSaveDataV4*>(songcore_rs_save_data_v4(std::string(levelPath).c_str()));
    }

    SongCore::CustomJSONData::CustomLevelInfoSaveDataV2* LevelLoader::GetStandardSaveData(std::filesystem::path const& path) {
        return GetSaveDataFromV3(path);
    }

    SongCore::CustomJSONData::CustomLevelInfoSaveDataV2* LevelLoader::GetSaveDataFromV3(std::filesystem::path const& path) {
        if (path.empty()) {
            ERROR("Provided path was empty!");
            return nullptr;
        }

        std::u16string text;
        if (!songcore_rs_read_info(path.c_str(), StoreText, &text)) return nullptr;

        try {
            auto standardSaveData = CustomJSONData::SaveDataFactory::Create(GlobalNamespace::StandardLevelInfoSaveData::DeserializeFromJSONString(text), text);

            if (!standardSaveData) {
                ERROR("Cannot load file from path: {}!", path.string());
                return nullptr;
            }

            auto opt = i2c::try_cast<SongCore::CustomJSONData::CustomLevelInfoSaveDataV2*>(standardSaveData);
            if (!opt) {
                ERROR("Cannot load file {} as CustomLevelInfoSaveDataV2!", path.string());
            }
            return opt;
        } catch(std::runtime_error& e) {
            ERROR("GetSaveDataFromV3 can't Load File {}: {}!", path.string(), e.what());
        } catch (...) {
            ERROR("GetSaveDataFromV3 can't Load File {}: Unknown error, may be invalid JSON!", path.string());
        }

        // we errored out while doing things. return null
        return nullptr;
    }

    SongCore::CustomJSONData::CustomBeatmapLevelSaveDataV4* LevelLoader::GetSaveDataFromV4(std::filesystem::path const& path) {
        if (path.empty()) {
            ERROR("Provided path was empty!");
            return nullptr;
        }

        std::u16string infoText;
        if (!songcore_rs_read_info(path.c_str(), StoreText, &infoText)) return nullptr;

        try {
            auto beatmapLevelSaveData = CustomJSONData::SaveDataFactory::Create(Newtonsoft::Json::JsonConvert::DeserializeObject<BeatmapLevelSaveDataVersion4::BeatmapLevelSaveData*>(infoText), infoText);

            if (!beatmapLevelSaveData) {
                ERROR("Cannot load file from path: {}!", path.string());
                return nullptr;
            }

            auto opt = i2c::try_cast<SongCore::CustomJSONData::CustomBeatmapLevelSaveDataV4*>(beatmapLevelSaveData);
            if (!opt) {
                ERROR("Cannot load file {} as CustomBeatmapLevelSaveDataV4!", path.string());
            }
            return opt;
        } catch(std::runtime_error& e) {
            ERROR("GetSaveDataFromV4 can't Load File {}: {}!", path.string(), e.what());
        } catch (...) {
            ERROR("GetSaveDataFromV4 can't Load File {}: Unknown error, may be invalid JSON!", path.string());
        }

        // we errored out while doing things. return null
        return nullptr;
    }

    StringW EmptyString() {
        static ConstString empty("");
        return empty;
    }

    #define FixEmptyString(name) \
    if (!name) { \
        name = EmptyString(); \
    }

    CustomBeatmapLevel* LevelLoader::LoadCustomBeatmapLevel(std::filesystem::path const& levelPath, bool wip, SongCore::CustomJSONData::CustomLevelInfoSaveDataV2* saveData, std::string& hashOut) {
        if (!saveData) {
            #ifdef THROW_ON_MISSING_DATA
            throw std::runtime_error(fmt::format("saveData was null for level @ {}", levelPath.string()));
            #else
            WARNING("saveData was null for level @ {}", levelPath.string());
            return nullptr;
            #endif
        }

        LevelFiles files(levelPath, saveData);
        if (!files.Verify()) {
            #ifdef THROW_ON_MISSING_DATA
            throw std::runtime_error(fmt::format("Map {} was missing files!", levelPath.string()));
            #else
            WARNING("Map {} was missing files!", levelPath.string());
            return nullptr;
            #endif
        }

        auto hashOpt = files.Hash();
        if (!hashOpt) {
            WARNING("Could not hash level @ {}", levelPath.string());
            return nullptr;
        }
        hashOut = *hashOpt;

        std::string levelId = fmt::format("{}{}{}", RuntimeSongLoader::CUSTOM_LEVEL_PREFIX_ID, hashOut, wip ? " WIP" : "");

        auto songName = saveData->songName;
        FixEmptyString(songName)
        auto songSubName = saveData->songSubName;
        FixEmptyString(songSubName);
        auto songAuthorName = saveData->songAuthorName;
        FixEmptyString(songAuthorName);
        auto levelAuthorName = saveData->levelAuthorName;
        FixEmptyString(levelAuthorName);

        auto bpm = saveData->beatsPerMinute;
        auto songTimeOffset = saveData->songTimeOffset;
        auto previewStartTime = saveData->previewStartTime;
        auto previewDuration = saveData->previewDuration;

        if (!saveData->environmentName) saveData->_environmentName = EmptyString();
        auto environmentInfo = GetEnvironmentInfo(saveData->environmentName, false);
        if (!saveData->allDirectionsEnvironmentName) saveData->_allDirectionsEnvironmentName = EmptyString();
        auto allDirectionsEnvironmentInfo = GetEnvironmentInfo(saveData->allDirectionsEnvironmentName, true);
        if (!saveData->environmentNames) saveData->_environmentNames = ArrayW<StringW>::New();
        auto environmentInfos = GetEnvironmentInfos(saveData->environmentNames);
        if (!saveData->colorSchemes) saveData->_colorSchemes = ArrayW<GlobalNamespace::BeatmapLevelColorSchemeSaveData*>::New();
        auto colorSchemes = GetColorSchemes(saveData->colorSchemes);
        if (!saveData->difficultyBeatmapSets) saveData->_difficultyBeatmapSets = ArrayW<GlobalNamespace::StandardLevelInfoSaveData::DifficultyBeatmapSet*>::New();

        auto songLength = files.Length();
        if (!songLength) {
            songLength = GetLengthFromMap(levelPath, saveData);
            songcore_rs_level_set_length(levelPath.c_str(), *songLength);
        }
        float songDuration = *songLength;

        std::vector<GlobalNamespace::EnvironmentName> environmentNameList;
        if (environmentInfos.size() == 0) {
            environmentNameList.emplace_back(
                environmentInfo->serializedName
            );
            environmentNameList.emplace_back(
                allDirectionsEnvironmentInfo->serializedName
            );
        } else {
            for (auto info : environmentInfos) {
                environmentNameList.emplace_back(
                    info->serializedName
                );
            }
        }

        auto allMappers = ArrayW<StringW>({ levelAuthorName });
        auto allLighters = ArrayW<StringW>::New();

        auto previewMediaData = GetPreviewMediaData(levelPath, saveData->coverImageFilename, saveData->songFilename);
        auto [beatmapLevelData, beatmapBasicData] = GetBeatmapLevelAndBasicData(levelPath, levelId, environmentNameList, colorSchemes, saveData);

        if(beatmapBasicData->Count == 0) {
            return nullptr;
        }

        auto result = CustomBeatmapLevel::New(
            levelPath.string(),
            saveData,
            nullptr,
            beatmapLevelData->i___GlobalNamespace__IBeatmapLevelData(),
            false,
            levelId,
            songName,
            songSubName,
            songAuthorName,
            allMappers,
            allLighters,
            bpm,
            -6.0f,
            songTimeOffset,
            previewStartTime,
            previewDuration,
            songDuration,
            GlobalNamespace::PlayerSensitivityFlag::Safe,
            previewMediaData->i___GlobalNamespace__IPreviewMediaData(),
            beatmapBasicData
        );

        return result;
    }

    // LevelLoader.CreateBeatmapLevelFromV4
    CustomBeatmapLevel* LevelLoader::LoadCustomBeatmapLevel(std::filesystem::path const& levelPath, bool wip, SongCore::CustomJSONData::CustomBeatmapLevelSaveDataV4* saveData, std::string& hashOut) {
        if (!saveData) {
            WARNING("saveData was null for level @ {}", levelPath.string());
            #ifdef THROW_ON_MISSING_DATA
            throw std::runtime_error(fmt::format("saveData was null for level @ {}", levelPath.string()));
            #else
            return nullptr;
            #endif
        }

        LevelFiles files(levelPath, saveData);
        if (!files.Verify()) {
            WARNING("Map {} was missing files!", levelPath.string());
            #ifdef THROW_ON_MISSING_DATA
            throw std::runtime_error(fmt::format("Map {} was missing files!", levelPath.string()));
            #else
            return nullptr;
            #endif
        }

        auto hashOpt = files.Hash();
        if (!hashOpt) {
            WARNING("Could not hash level @ {}", levelPath.string());
            return nullptr;
        }
        hashOut = *hashOpt;

        std::string levelId = fmt::format("{}{}{}", RuntimeSongLoader::CUSTOM_LEVEL_PREFIX_ID, hashOut, wip ? " WIP" : "");

        auto [songName, songSubName, songAuthorName] = saveData->song;
        FixEmptyString(songName)
        FixEmptyString(songSubName);
        FixEmptyString(songAuthorName);

        auto bpm = saveData->audio.bpm;
        auto lufs = (saveData->audio.lufs != 0.0f) ? saveData->audio.lufs : (-6.0f);
        auto previewStartTime = saveData->audio.previewStartTime;
        auto previewDuration = saveData->audio.previewDuration;

        auto songLength = files.Length();
        if (!songLength) {
            songLength = GetLengthFromMap(levelPath, saveData);
            songcore_rs_level_set_length(levelPath.c_str(), *songLength);
        }
        float songDuration = *songLength;

        auto previewFilename = saveData->songPreviewFilename;
        if (!previewFilename || previewFilename.empty()) previewFilename = saveData->audio.songFilename;
        auto previewMediaData = GetPreviewMediaData(levelPath, saveData->coverImageFilename, previewFilename);
        auto [beatmapLevelData, beatmapBasicData] = GetBeatmapLevelAndBasicData(levelPath, levelId, saveData);

        if(beatmapBasicData->Count == 0) {
            return nullptr;
        }

        auto allMappers = ListW<StringW>::New();
        auto allLighters = ListW<StringW>::New();

        for (auto diffBeatmap : saveData->difficultyBeatmaps) {
            for (auto author : diffBeatmap->beatmapAuthors.mappers) {
                allMappers->Add(author);
            }
            for (auto author : diffBeatmap->beatmapAuthors.lighters) {
                allLighters->Add(author);
            }
        }

        auto result = CustomBeatmapLevel::New(
            levelPath.string(),
            nullptr,
            saveData,
            beatmapLevelData->i___GlobalNamespace__IBeatmapLevelData(),
            false,
            levelId,
            songName,
            songSubName,
            songAuthorName,
            allMappers.to_array(),
            allLighters.to_array(),
            bpm,
            lufs,
            0.0f,
            previewStartTime,
            previewDuration,
            songDuration,
            GlobalNamespace::PlayerSensitivityFlag::Safe,
            previewMediaData->i___GlobalNamespace__IPreviewMediaData(),
            beatmapBasicData
        );

        return result;
    }


    // V2 | V3
    std::pair<GlobalNamespace::FileSystemBeatmapLevelData*, LevelLoader::BeatmapBasicDataDict*> LevelLoader::GetBeatmapLevelAndBasicData(std::filesystem::path const& levelPath, std::string_view levelID, std::span<GlobalNamespace::EnvironmentName const> environmentNames, std::span<GlobalNamespace::ColorScheme* const> colorSchemes, CustomJSONData::CustomLevelInfoSaveDataV2* saveData) {
        auto fileDifficultyBeatmapsDict = System::Collections::Generic::Dictionary_2<CharacteristicDifficultyPair, GlobalNamespace::FileDifficultyBeatmap*>::New_ctor();
        auto basicDataDict = LevelLoader::BeatmapBasicDataDict::New_ctor();
        bool saveDataHadEnvNames = saveData->environmentNames.size() > 0;

        for (auto beatmapSet : saveData->difficultyBeatmapSets) {
            auto characteristicName = static_cast<std::string>(beatmapSet->beatmapCharacteristicName);
            songcore_rs_characteristic_info characteristicInfo;
            if (!songcore_rs_characteristic_by_serialized_name(characteristicName.data(), characteristicName.size(), &characteristicInfo)) {
                #ifdef THROW_ON_MISSING_DATA
                    throw std::runtime_error(fmt::format("Got null characteristic for characteristic name {}", beatmapSet->beatmapCharacteristicName));
                #else
                    WARNING("Got null characteristic for characteristic name {}, skipping...", beatmapSet->beatmapCharacteristicName);
                    continue;
                #endif
            }

            for (auto difficultyBeatmap : beatmapSet->difficultyBeatmaps) {
                GlobalNamespace::BeatmapDifficulty difficulty;
                auto parseSuccess = GlobalNamespace::BeatmapDifficultySerializedMethods::BeatmapDifficultyFromSerializedName(
                    difficultyBeatmap->difficulty,
                    by_ref(difficulty)
                );

                if (!parseSuccess) {
                    #ifdef THROW_ON_MISSING_DATA
                        throw std::runtime_error(fmt::format("Failed to parse a diff string: {}", difficultyBeatmap->difficulty));
                    #else
                        WARNING("Failed to parse a diff string: {}, skipping...", difficultyBeatmap->difficulty);
                        continue;
                    #endif
                }

                auto beatmapPath = levelPath / std::string(difficultyBeatmap->beatmapFilename);
                if (!std::filesystem::is_regular_file(beatmapPath)) {
                    #ifdef THROW_ON_MISSING_DATA
                        throw std::runtime_error(fmt::format("Diff file '{}' does not exist", beatmapPath.string()));
                    #else
                        WARNING("Diff file '{}' does not exist, skipping...", beatmapPath.string());
                        continue;
                    #endif
                }

                auto const dictKey = CharacteristicDifficultyPair(
                    GlobalNamespace::BeatmapCharacteristic(characteristicInfo.sorting_order),
                    difficulty
                );
                if (fileDifficultyBeatmapsDict->ContainsKey(dictKey)) {
                    #ifdef THROW_ON_MISSING_DATA
                        throw std::runtime_error(fmt::format("Duplicate characteristic/difficulty: {}/{}", characteristicInfo.serialized_name, (int) difficulty));
                    #else
                        WARNING("Duplicate characteristic/difficulty: {}/{}", characteristicInfo.serialized_name, (int) difficulty);
                        continue;
                    #endif
                }

                // This is v3 apparently so no need for a lightshow
                fileDifficultyBeatmapsDict->Add(
                    dictKey,
                    GlobalNamespace::FileDifficultyBeatmap::New_ctor(
                        beatmapPath.string(),
                        ""
                    )
                );

                // if we have env names, use the idx, otherwise use whether the char had rotation (no rot means use default env, otherwise use rotation env)
                int envNameIndex = saveDataHadEnvNames ? difficultyBeatmap->environmentNameIdx : characteristicInfo.contains_rotation_events ? 1 : 0;
                if (envNameIndex < 0 || static_cast<std::size_t>(envNameIndex) >= environmentNames.size()) {
                    throw std::out_of_range(fmt::format("Environment index {} is out of range for {} environments", envNameIndex, environmentNames.size()));
                }
                const auto environmentName = environmentNames[envNameIndex];
                int colorSchemeIndex = difficultyBeatmap->beatmapColorSchemeIdx;
                auto colorScheme = (colorSchemeIndex >= 0 && colorSchemeIndex < colorSchemes.size()) ? colorSchemes[colorSchemeIndex] : nullptr;

                basicDataDict->Add(
                    BeatmapBasicDataKey(GlobalNamespace::GameplayType::BeatSaber, dictKey.Item1, dictKey.Item2),
                    GlobalNamespace::BeatmapBasicData::New_ctor(
                        difficultyBeatmap->noteJumpMovementSpeed,
                        difficultyBeatmap->noteJumpStartBeatOffset,
                        environmentName,
                        colorScheme,
                        0,
                        0,
                        0,
                        0,
                        ArrayW<StringW>::New(),
                        ArrayW<StringW>::New()
                    )
                );
            }
        }

        return {
            GlobalNamespace::FileSystemBeatmapLevelData::New_ctor(
                levelID,
                (levelPath / std::string(saveData->songFilename)).string(),
                "",
                fileDifficultyBeatmapsDict
            ),
            basicDataDict
        };
    }

    // V4
    // implementation of CustomLevelLoader.CreateBeatmapLevelDataFromV4
    std::pair<GlobalNamespace::FileSystemBeatmapLevelData*, LevelLoader::BeatmapBasicDataDict*> LevelLoader::GetBeatmapLevelAndBasicData(std::filesystem::path const& levelPath, std::string_view levelID, CustomJSONData::CustomBeatmapLevelSaveDataV4* saveData) {
        if (!saveData->environmentNames || saveData->environmentNames.empty()) {
            throw std::runtime_error("V4 map must declare at least one environment name");
        }

        auto fileDifficultyBeatmapsDict = System::Collections::Generic::Dictionary_2<CharacteristicDifficultyPair, GlobalNamespace::FileDifficultyBeatmap*>::New_ctor();
        auto basicDataDict = LevelLoader::BeatmapBasicDataDict::New_ctor();

        std::vector<GlobalNamespace::EnvironmentName> environmentNames;
        INFO("Environments {}", fmt::join(saveData->environmentNames, ";"));

        for (StringW name : saveData->environmentNames) {
            environmentNames.emplace_back(
                GetEnvironmentInfo(name, false)->serializedName
            );
            INFO("Environment {}",
                 GetEnvironmentInfo(name, false)->serializedName);
        }

        auto colorSchemes = ListW<GlobalNamespace::ColorScheme*>::New();
        static auto ConvertHTMLStringToColor = [](StringW colorString) {
            static constexpr UnityEngine::Color black{0.0f, 0.0f, 0.0f, 1.0f};
            if (!colorString) return black;
            auto colorHtmlString = std::string(colorString);
            // if color does not start with # the library fails to parse the hex color. need to prepend that.
            // this is different from PC where it just assumes a hex string means hex color
            if (!colorHtmlString.starts_with('#')) colorHtmlString = fmt::format("#{}", colorHtmlString);
            auto color = BSML::Utilities::ParseHTMLColorOpt(colorHtmlString);
            if (!color)
                return UnityEngine::Color::get_black();
            return color.value();
        };
        if (saveData->colorSchemes && !saveData->colorSchemes.empty()) {
            const bool legacyColorOverrides = saveData->version && songcore_rs_has_legacy_color_overrides(std::string(saveData->version).c_str());
            for (int i = 0; i < saveData->colorSchemes.size(); i++) {
                auto colorScheme = saveData->colorSchemes[i];
                auto name = colorScheme->colorSchemeName;
                bool nonLocalized = true;
                bool editable = false;
                auto saberAColor = ConvertHTMLStringToColor(colorScheme->saberAColor);
                auto saberBColor = ConvertHTMLStringToColor(colorScheme->saberBColor);
                auto obstaclesColor = ConvertHTMLStringToColor(colorScheme->obstaclesColor);
                auto envColor0 = ConvertHTMLStringToColor(colorScheme->environmentColor0);
                auto envColor1 = ConvertHTMLStringToColor(colorScheme->environmentColor1);
                auto envColor0Boost = ConvertHTMLStringToColor(colorScheme->environmentColor0Boost);
                auto envColor1Boost = ConvertHTMLStringToColor(colorScheme->environmentColor1Boost);

                auto scheme = GlobalNamespace::ColorScheme::New_ctor(
                    name,
                    name,
                    nonLocalized,
                    name,
                    editable,
                    legacyColorOverrides || colorScheme->overrideNotes,
                    saberAColor,
                    saberBColor,
                    legacyColorOverrides || colorScheme->overrideLights,
                    envColor0,
                    envColor1,
                    {1, 1, 1, 1},
                    true,
                    envColor0Boost,
                    envColor1Boost,
                    {1, 1, 1, 1},
                    obstaclesColor
                );

                INFO("ColorScheme ptr: {}", fmt::ptr(scheme));

                colorSchemes->Add(scheme);
            }
        }

        for (auto diffBeatmap : saveData->difficultyBeatmaps) {
            auto characteristicName = static_cast<std::string>(diffBeatmap->characteristic);
            songcore_rs_characteristic_info characteristicInfo;
            if (!songcore_rs_characteristic_by_serialized_name(characteristicName.data(), characteristicName.size(), &characteristicInfo)) {
                WARNING("Got null characteristic for characteristic name {}, skipping...", diffBeatmap->characteristic);
                #ifdef THROW_ON_MISSING_DATA
                    throw std::runtime_error(fmt::format("Got null characteristic for characteristic name {}", diffBeatmap->characteristic));
                #else
                    continue;
                #endif
            }

            GlobalNamespace::BeatmapDifficulty difficulty;
            auto parseSuccess = GlobalNamespace::BeatmapDifficultySerializedMethods::BeatmapDifficultyFromSerializedName(
                diffBeatmap->difficulty,
                by_ref(difficulty)
            );

            if (!parseSuccess) {
                WARNING("Failed to parse a diff string: {}, skipping...", diffBeatmap->difficulty);
                #ifdef THROW_ON_MISSING_DATA
                    throw std::runtime_error(fmt::format("Failed to parse a diff string: {}", diffBeatmap->difficulty));
                #else
                    continue;
                #endif
            }

            auto beatmapPath = levelPath / std::string(diffBeatmap->beatmapDataFilename);
            if (!std::filesystem::is_regular_file(beatmapPath)) {
                WARNING("Diff file '{}' does not exist, skipping...", beatmapPath.string());
                #ifdef THROW_ON_MISSING_DATA
                    throw std::runtime_error(fmt::format("Diff file '{}' does not exist", beatmapPath.string()));
                #else
                    continue;
                #endif
            }

            std::filesystem::path lightingPath;
            if (auto filename = diffBeatmap->lightshowDataFilename; filename && !filename.empty()) {
                lightingPath = levelPath / std::string(filename);
            }
            if (!lightingPath.empty() && !std::filesystem::is_regular_file(lightingPath)) {
                WARNING("Diff Lighting file '{}' does not exist, skipping...", lightingPath.string());
                #ifdef THROW_ON_MISSING_DATA
                    throw std::runtime_error(fmt::format("Diff Lighting file '{}' does not exist", lightingPath.string()));
                #else
                    continue;
                #endif
            }

            auto const dictKey = CharacteristicDifficultyPair(
                GlobalNamespace::BeatmapCharacteristic(characteristicInfo.sorting_order),
                difficulty
            );
            if (fileDifficultyBeatmapsDict->ContainsKey(dictKey)) {
                #ifdef THROW_ON_MISSING_DATA
                    throw std::runtime_error(fmt::format("Duplicate characteristic/difficulty: {}/{}", characteristicInfo.serialized_name, (int) difficulty));
                #else
                    WARNING("Duplicate characteristic/difficulty: {}/{}", characteristicInfo.serialized_name, (int) difficulty);
                    continue;
                #endif
            }

            fileDifficultyBeatmapsDict->Add(
                dictKey,
                GlobalNamespace::FileDifficultyBeatmap::New_ctor(
                    beatmapPath.string(),
                    lightingPath.string()
                )
            );

            ListW<StringW> mappers = ListW<StringW>::New();
            ListW<StringW> lighters = ListW<StringW>::New();

            for (auto author : diffBeatmap->beatmapAuthors.mappers) {
                mappers->Add(author);
            }
            for (auto author : diffBeatmap->beatmapAuthors.lighters) {
                lighters->Add(author);
            }

            const auto envNameIndex = diffBeatmap->environmentNameIdx;
            if (envNameIndex < 0 || static_cast<std::size_t>(envNameIndex) >= environmentNames.size()) {
                throw std::out_of_range(fmt::format("Environment index {} is out of range for {} environments", envNameIndex, environmentNames.size()));
            }
            const auto environmentName = environmentNames[envNameIndex];
			auto colorScheme = ((diffBeatmap->beatmapColorSchemeIdx >= 0 && diffBeatmap->beatmapColorSchemeIdx < colorSchemes.size()) ? colorSchemes[diffBeatmap->beatmapColorSchemeIdx] : nullptr);

            INFO("Creating basic data with env name {} and color scheme {}", environmentName._environmentName, colorScheme ? colorScheme->colorSchemeId : "null");

            basicDataDict->Add(
                    BeatmapBasicDataKey(GlobalNamespace::GameplayType::BeatSaber, dictKey.Item1, dictKey.Item2),
                    GlobalNamespace::BeatmapBasicData::New_ctor(
                        diffBeatmap->noteJumpMovementSpeed,
                        diffBeatmap->noteJumpStartBeatOffset,
                        environmentName,
                        colorScheme,
                        0,
                        0,
                        0,
                        0,
                        mappers.to_array(),
                        lighters.to_array()
                    )
                );
        }

        return {
            GlobalNamespace::FileSystemBeatmapLevelData::New_ctor(
                levelID,
                (levelPath / std::string(saveData->audio.songFilename)).string(),
                (levelPath / std::string(saveData->audio.audioDataFilename)).string(),
                fileDifficultyBeatmapsDict
            ),
            basicDataDict
        };
    }

    GlobalNamespace::FileSystemPreviewMediaData* LevelLoader::GetPreviewMediaData(std::filesystem::path const& levelPath, StringW coverImageFilename, StringW songFilename) {
        return GlobalNamespace::FileSystemPreviewMediaData::New_ctor(
            _spriteAsyncLoader,
            _clipLoader,
            levelPath.string(),
            coverImageFilename,
            songFilename
        );
    }

    GlobalNamespace::EnvironmentInfoSO* LevelLoader::GetEnvironmentInfo(StringW environmentName, bool allDirections) {
        auto env = _environmentsListModel->GetEnvironmentInfoBySerializedName(environmentName);
        if (!env)
            env = _environmentsListModel->GetFirstEnvironmentInfoWithType(allDirections ? GlobalNamespace::EnvironmentType::Circle : GlobalNamespace::EnvironmentType::Normal);
        return env;
    }

    ArrayW<GlobalNamespace::EnvironmentInfoSO*> LevelLoader::GetEnvironmentInfos(std::span<StringW const> environmentsNames) {
        if (environmentsNames.empty()) return ArrayW<GlobalNamespace::EnvironmentInfoSO*>::New();
        auto envs = ListW<GlobalNamespace::EnvironmentInfoSO*>::New();

        for (auto environmentName : environmentsNames) {
            envs->Add(GetEnvironmentInfo(environmentName, false));
        }

        return envs->ToArray();
    }

    ArrayW<GlobalNamespace::ColorScheme*> LevelLoader::GetColorSchemes(std::span<GlobalNamespace::BeatmapLevelColorSchemeSaveData* const> colorSchemeDatas) {
        if (colorSchemeDatas.empty()) return ArrayW<GlobalNamespace::ColorScheme*>::New();

        auto colorSchemes = ListW<GlobalNamespace::ColorScheme*>::New();
        for (auto saveData : colorSchemeDatas) {
            auto colorScheme = saveData->colorScheme;
            if (colorScheme) {
                colorSchemes->Add(
                    GlobalNamespace::ColorScheme::New_ctor(
                        colorScheme->colorSchemeId,
                        "",
                        false,
                        "",
                        false,
                        true,
                        colorScheme->saberAColor,
                        colorScheme->saberBColor,
                        true,
                        colorScheme->environmentColor0,
                        colorScheme->environmentColor1,
                        {1, 1, 1, 1},
                        true,
                        colorScheme->environmentColor0Boost,
                        colorScheme->environmentColor1Boost,
                        {1, 1, 1, 1},
                        colorScheme->obstaclesColor
                    )
                );
            }
        }
        return colorSchemes->ToArray();
    }

    float LevelLoader::GetLengthFromMap(std::filesystem::path const& levelPath, CustomJSONData::CustomLevelInfoSaveDataV2* saveData) {
        try {
            static auto GetFirstAvailableDiffFile = [](std::filesystem::path const& levelPath, CustomJSONData::CustomLevelInfoSaveDataV2* saveData) -> GlobalNamespace::StandardLevelInfoSaveData::DifficultyBeatmap* {
                for (auto set : saveData->difficultyBeatmapSets) {
                    auto beatmaps = set->difficultyBeatmaps;
                    for (auto itr = beatmaps.rbegin(); itr != beatmaps.rend(); itr ++) {
                        std::string fileName((*itr)->beatmapFilename);
                        if (!fileName.empty() && std::filesystem::is_regular_file(levelPath / fileName)) {
                            return *itr;
                        }
                    }
                }

                return nullptr;
            };

            auto diff = GetFirstAvailableDiffFile(levelPath, saveData);
            if (!diff) {
                WARNING("No diff files were found for level {} to get beatmap length", levelPath.string());
                return 0;
            }

            auto beatmapFilePath = levelPath / std::string(diff->beatmapFilename);
            auto saveDataString = ReadText(beatmapFilePath);
            auto beatmapSaveData = UnityEngine::JsonUtility::FromJson<BeatmapSaveDataVersion3::BeatmapSaveData*>(saveDataString);

            if (!beatmapSaveData) {
                WARNING("Could not parse beatmap savedata for time from savedata string {}", utf8::utf16to8(saveDataString));
                return 0;
            }

            float highestBeat = 0.0f;
            if (beatmapSaveData->colorNotes && beatmapSaveData->colorNotes->Count > 0) {
                for (auto note : ListW<::BeatmapSaveDataVersion3::ColorNoteData*>(beatmapSaveData->colorNotes)) {
                    auto beat = note->beat;
                    if (beat > highestBeat) highestBeat = beat;
                }
            }

            if (beatmapSaveData->basicBeatmapEvents && beatmapSaveData->basicBeatmapEvents->Count > 0) {
                for (auto event : ListW<::BeatmapSaveDataVersion3::BasicEventData*>(beatmapSaveData->basicBeatmapEvents)) {
                    auto beat = event->beat;
                    if (beat > highestBeat) highestBeat = beat;
                }
            }

            auto bmpInTimeProcessor = GlobalNamespace::BpmTimeProcessor::New_ctor(saveData->beatsPerMinute, beatmapSaveData->bpmEvents->i___System__Collections__Generic__IReadOnlyList_1_T_());
            return bmpInTimeProcessor->ConvertBeatToTime(highestBeat);
        } catch (std::exception const& e) {
            ERROR("While determining length from map, caught exception {}: {}", typeid(e).name(), e.what());
        } catch (...) {
            ERROR("While determining length from map, caught error {} with no known what()!", typeid(std::current_exception()).name());
        }

        WARNING("Getting length from map failed, so duration will be 0");
        // we somehow failed, so we return 0
        return 0;
    }

    float LevelLoader::GetLengthFromMap(std::filesystem::path const& levelPath, CustomJSONData::CustomBeatmapLevelSaveDataV4* saveData) {
        try {
            static auto GetFirstAvailableDiffFile = [](std::filesystem::path const& levelPath, CustomJSONData::CustomBeatmapLevelSaveDataV4* saveData) -> BeatmapLevelSaveDataVersion4::BeatmapLevelSaveData::DifficultyBeatmap* {
                for (auto beatmap : saveData->difficultyBeatmaps) {
                    std::string fileName(beatmap->beatmapDataFilename);
                    if (!fileName.empty() && std::filesystem::is_regular_file(levelPath / fileName)) {
                        return beatmap;
                    }
                }

                return nullptr;
            };

            auto diff = GetFirstAvailableDiffFile(levelPath, saveData);
            if (!diff) {
                WARNING("No diff files were found for level {} to get beatmap length", levelPath.string());
                return 0;
            }

            auto beatmapFilePath = levelPath / std::string(diff->beatmapDataFilename);
            auto saveDataString = ReadText(beatmapFilePath);
            auto beatmapSaveData = UnityEngine::JsonUtility::FromJson<BeatmapSaveDataVersion4::BeatmapSaveData*>(saveDataString);

            if (!beatmapSaveData) {
                WARNING("Could not parse beatmap savedata for time from savedata string {}", utf8::utf16to8(saveDataString));
                return 0;
            }

            float highestBeat = 0.0f;
            if (beatmapSaveData->colorNotes && !beatmapSaveData->colorNotes.empty()) {
                for (auto note : ListW<::BeatmapSaveDataVersion4::BeatmapBeatIndex*>(beatmapSaveData->colorNotes.ref_to())) {
                  auto beat = note->beat;
                  highestBeat = std::max(beat, highestBeat);

                }
            }
            if (auto filename = diff->lightshowDataFilename; filename && !filename.empty()) {
                auto lightshowText = ReadText(levelPath / std::string(filename));
                auto lightshowSaveData = UnityEngine::JsonUtility::FromJson<BeatmapSaveDataVersion4::LightshowSaveData*>(lightshowText);
                if (lightshowSaveData && lightshowSaveData->basicEvents) {
                    for (auto event : ListW<::BeatmapSaveDataVersion4::BeatIndex*>(lightshowSaveData->basicEvents.ref_to())) {
                        highestBeat = std::max(event->beat, highestBeat);
                    }
                }
            }

            auto audioFilePath = levelPath / std::string(saveData->audio.audioDataFilename);
            auto audioSaveDataString = ReadText(audioFilePath);
            auto audioSaveData = UnityEngine::JsonUtility::FromJson<BeatmapLevelSaveDataVersion4::AudioSaveData*>(audioSaveDataString);

            auto bmpInTimeProcessor = GlobalNamespace::BpmTimeProcessor::New_ctor(audioSaveData);
            return bmpInTimeProcessor->ConvertBeatToTime(highestBeat);
        } catch (std::exception const& e) {
            ERROR("While determining length from map, caught exception {}: {}", typeid(e).name(), e.what());
        } catch (...) {
            ERROR("While determining length from map, caught error {} with no known what()!", typeid(std::current_exception()).name());
        }

        WARNING("Getting length from map failed, so duration will be 0");
        // we somehow failed, so we return 0
        return 0;
    }
}
