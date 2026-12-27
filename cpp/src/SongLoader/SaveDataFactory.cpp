#include "SongLoader/SaveDataFactory.hpp"
#include "logging.hpp"
#include "Utils/Errors.hpp"

#include "GlobalNamespace/BeatmapLevelColorSchemeSaveData.hpp"
#include "GlobalNamespace/PlayerSaveData.hpp"
#include "UnityEngine/Color.hpp"

namespace SongCore::CustomJSONData {
    CustomLevelInfoSaveDataV2* SaveDataFactory::Create(GlobalNamespace::StandardLevelInfoSaveData* saveData, std::u16string_view stringData) {
        if (!saveData) {
            WARNING("Save Data is not valid!");
            return nullptr;
        }
        if (!saveData->difficultyBeatmapSets) {
            WARNING("Save Data has no difficulty beatmaps!");
            return nullptr;
        }

        auto customBeatmapSets = ArrayW<GlobalNamespace::StandardLevelInfoSaveData::DifficultyBeatmapSet*>(saveData->difficultyBeatmapSets.size());

        CustomLevelInfoSaveDataV2 *customSaveData =
                CustomLevelInfoSaveDataV2::New_ctor(
                    saveData->songName,
                    saveData->songSubName,
                    saveData->songAuthorName,
                    saveData->levelAuthorName,
                    saveData->beatsPerMinute,
                    saveData->songTimeOffset,
                    saveData->shuffle,
                    saveData->shufflePeriod,
                    saveData->previewStartTime,
                    saveData->previewDuration,
                    saveData->songFilename,
                    saveData->coverImageFilename,
                    saveData->environmentName,
                    saveData->allDirectionsEnvironmentName,
                    saveData->environmentNames,
                    saveData->colorSchemes,
                    customBeatmapSets
                );


        auto sharedDoc = std::make_shared<DocumentUTF16>();
        customSaveData->_customSaveDataInfo = CustomSaveDataInfo();
        customSaveData->_customSaveDataInfo->saveDataVersion = CustomSaveDataInfo::SaveDataVersion::V3;
        customSaveData->_customSaveDataInfo->doc = sharedDoc;

        rapidjson::GenericDocument<rapidjson::UTF16<char16_t>> &doc = *sharedDoc;
        doc.Parse(stringData.data());
        if (doc.HasParseError()) {
            Utils::PrintJSONError<rapidjson::UTF16<char16_t>>(doc, "loading custom level info v2", stringData);
            return nullptr;
        }

        // The game has already parsed these colors, but defaults missing alpha to 0.
        // Grouped lights multiply brightness by alpha, leaving RGB-only colors unlit.
        // Use the original JSON to distinguish missing alpha from an intentional 0.
        auto schemesItr = doc.FindMember(u"_colorSchemes");
        if (saveData->colorSchemes && schemesItr != doc.MemberEnd() && schemesItr->value.IsArray()) {
            auto const& schemesJson = schemesItr->value;
            // Match JSON entries to saved schemes by index, staying within both arrays.
            for (rapidjson::SizeType i = 0; i < schemesJson.Size() && i < saveData->colorSchemes.size(); ++i) {
                auto entry = saveData->colorSchemes[i];
                if (!entry || !entry->colorScheme || !schemesJson[i].IsObject()) continue;
                // Color fields are nested under _colorSchemes[i].colorScheme.
                auto schemeItr = schemesJson[i].FindMember(u"colorScheme");
                if (schemeItr == schemesJson[i].MemberEnd() || !schemeItr->value.IsObject()) continue;
                auto const& json = schemeItr->value;
                auto defaultMissingAlpha = [&json](char16_t const* name, UnityEngine::Color& color) {
                    auto member = json.FindMember(name);
                    // Match PC SongCore's default of 1 only for a color object without "a".
                    // Keep explicit alpha values and absent/non-object colors unchanged.
                    if (member != json.MemberEnd() && member->value.IsObject() && !member->value.HasMember(u"a")) {
                        color.a = 1.0f;
                    }
                };
                // customSaveData shares these scheme objects, so update their colors in place.
                auto scheme = entry->colorScheme;
                defaultMissingAlpha(u"saberAColor", scheme->saberAColor);
                defaultMissingAlpha(u"saberBColor", scheme->saberBColor);
                defaultMissingAlpha(u"environmentColor0", scheme->environmentColor0);
                defaultMissingAlpha(u"environmentColor1", scheme->environmentColor1);
                defaultMissingAlpha(u"environmentColor0Boost", scheme->environmentColor0Boost);
                defaultMissingAlpha(u"environmentColor1Boost", scheme->environmentColor1Boost);
                defaultMissingAlpha(u"obstaclesColor", scheme->obstaclesColor);
            }
        }

        auto dataItr = doc.FindMember(u"_customData");
        if (dataItr != doc.MemberEnd()) {
            customSaveData->_customSaveDataInfo->customData = dataItr->value;
        }

        ValueUTF16 const& beatmapSetsArr = doc.FindMember(u"_difficultyBeatmapSets")->value;

        for (rapidjson::SizeType i = 0; i < beatmapSetsArr.Size(); i++) {
            ValueUTF16 const& beatmapSetJson = beatmapSetsArr[i];

            auto originalBeatmapSet = saveData->difficultyBeatmapSets[i];
            auto customBeatmaps = ArrayW<GlobalNamespace::StandardLevelInfoSaveData::DifficultyBeatmap *>(originalBeatmapSet->difficultyBeatmaps.size());

            auto const& difficultyBeatmaps = beatmapSetJson.FindMember(u"_difficultyBeatmaps")->value;

            for (rapidjson::SizeType j = 0; j < originalBeatmapSet->difficultyBeatmaps.size(); j++) {
                ValueUTF16 const& difficultyBeatmapJson = difficultyBeatmaps[j];
                auto originalBeatmap = originalBeatmapSet->difficultyBeatmaps[j];

                auto customBeatmap =
                    CustomDifficultyBeatmap::New_ctor(
                        originalBeatmap->difficulty,
                        originalBeatmap->difficultyRank,
                        originalBeatmap->beatmapFilename,
                        originalBeatmap->noteJumpMovementSpeed,
                        originalBeatmap->noteJumpStartBeatOffset,
                        originalBeatmap->beatmapColorSchemeIdx,
                        originalBeatmap->environmentNameIdx
                    );

                auto customDataItr = difficultyBeatmapJson.FindMember(u"_customData");
                if (customDataItr != difficultyBeatmapJson.MemberEnd()) {
                    customBeatmap->customData = customDataItr->value;
                }

                customBeatmaps[j] = customBeatmap;
            }

            auto customBeatmapSet = CustomDifficultyBeatmapSet::New_ctor(
                originalBeatmapSet->beatmapCharacteristicName,
                customBeatmaps
            );

            auto customDataItr = beatmapSetJson.FindMember(u"_customData");
            if (customDataItr != beatmapSetJson.MemberEnd()) {
                customBeatmapSet->customData = customDataItr->value;
            }

            customBeatmapSets[i] = customBeatmapSet;
        }
        return customSaveData;
    }

    CustomBeatmapLevelSaveDataV4* SaveDataFactory::Create(BeatmapLevelSaveDataVersion4::BeatmapLevelSaveData* saveData, std::u16string_view stringData) {
        if (!saveData) {
            WARNING("Save Data is not valid!");
            return nullptr;
        }
        if (!saveData->difficultyBeatmaps) {
            WARNING("Save Data has no difficulty beatmaps!");
            return nullptr;
        }

        auto customDiffBeatmaps = ArrayW<BeatmapLevelSaveDataVersion4::BeatmapLevelSaveData::DifficultyBeatmap*>(saveData->difficultyBeatmaps.size());

        CustomBeatmapLevelSaveDataV4 *customSaveData =
                CustomBeatmapLevelSaveDataV4::New_ctor();
        customSaveData->song = saveData->song;
        customSaveData->audio = saveData->audio;
        customSaveData->colorSchemes = saveData->colorSchemes;
        customSaveData->difficultyBeatmaps = customDiffBeatmaps;
        customSaveData->coverImageFilename = saveData->coverImageFilename;
        customSaveData->songPreviewFilename = saveData->songPreviewFilename;
        customSaveData->environmentNames = saveData->environmentNames;
        customSaveData->version = saveData->version;

        std::u16string_view str(stringData);

        auto sharedDoc = std::make_shared<DocumentUTF16>();
        customSaveData->_customSaveDataInfo = CustomSaveDataInfo();
        customSaveData->_customSaveDataInfo->saveDataVersion = CustomSaveDataInfo::SaveDataVersion::V4;
        customSaveData->_customSaveDataInfo->doc = sharedDoc;

        rapidjson::GenericDocument<rapidjson::UTF16<char16_t>> &doc = *sharedDoc;
        doc.Parse(str.data());
        if (doc.HasParseError()) {
            Utils::PrintJSONError(doc, "loading custom level info v4", str);
            return nullptr;
        }

        auto dataItr = doc.FindMember(u"customData");
        if (dataItr != doc.MemberEnd()) {
            customSaveData->_customSaveDataInfo->customData = dataItr->value;
        }

        ValueUTF16 const& beatmapsArr = doc.FindMember(u"difficultyBeatmaps")->value;

        for (rapidjson::SizeType i = 0; i < beatmapsArr.Size(); i++) {
            ValueUTF16 const& diffBeatmapJson = beatmapsArr[i];

            auto originalDiffBeatmap = saveData->difficultyBeatmaps[i];
            auto customDiffBeatmap = CustomDifficultyBeatmapV4::New_ctor(
                originalDiffBeatmap->beatmapAuthors,
                originalDiffBeatmap->beatmapColorSchemeIdx,
                originalDiffBeatmap->beatmapDataFilename,
                originalDiffBeatmap->characteristic,
                originalDiffBeatmap->difficulty,
                originalDiffBeatmap->environmentNameIdx,
                originalDiffBeatmap->lightshowDataFilename,
                originalDiffBeatmap->noteJumpMovementSpeed,
                originalDiffBeatmap->noteJumpStartBeatOffset
            );

            auto customDataItr = diffBeatmapJson.FindMember(u"customData");
            if (customDataItr != diffBeatmapJson.MemberEnd()) {
                customDiffBeatmap->customData = customDataItr->value;
            }

            customDiffBeatmaps[i] = customDiffBeatmap;
        }
        return customSaveData;
    }
}
