#include "hooking.hpp"
#include "logging.hpp"

#include "UI/IconCache.hpp"
#include "GlobalNamespace/BeatmapCharacteristicCollection.hpp"
#include "GlobalNamespace/BeatmapCharacteristicSegmentedControlController.hpp"
#include "GlobalNamespace/BeatmapDifficultySegmentedControlController.hpp"
#include "GlobalNamespace/BeatLineManager.hpp"
#include "GlobalNamespace/StandardLevelDetailView.hpp"
#include "GlobalNamespace/BeatmapDifficultyMethods.hpp"
#include "HMUI/IconSegmentedControl.hpp"
#include "HMUI/TextSegmentedControl.hpp"
#include "System/Collections/Generic/IReadOnlyList_1.hpp"
#include "System/Collections/Generic/IReadOnlyCollection_1.hpp"
#include "System/Collections/Generic/IEnumerable_1.hpp"
#include "System/Collections/Generic/IEnumerator_1.hpp"
#include "System/Collections/IEnumerable.hpp"
#include "System/Collections/IEnumerator.hpp"
#include "System/IDisposable.hpp"

#include "SongLoader/CustomBeatmapLevel.hpp"
#include "Characteristics.hpp"
#include "CustomJSONData.hpp"

#include "beatsaber-hook/listw.hpp"

// TODO: port to Rust. Blocked: both hooks get the labels and icons from
// `CustomBeatmapLevel::CustomSaveDataInfo`, a C++ custom type holding rapidjson values that
// stays C++ (docs/rust-interop.md), plus the C++ Characteristics registry and IconCache
// service. The segmented-control calls they finish with are plain bs_cordl.

struct TemporaryCharacteristicSegmentedControlData {
    int sortingOrder;
    UnityEngine::Sprite* icon;
    std::string label;
};

/// @brief method to set the custom characteristic labels on the passed segmented controller
void SetCustomCharacteristicLabels(GlobalNamespace::BeatmapCharacteristicSegmentedControlController* self, SongCore::SongLoader::CustomBeatmapLevel* customLevel);
/// @brief method to set the custom difficulty labels on the passed segmented controller
void SetCustomDifficultyLabels(GlobalNamespace::BeatmapDifficultySegmentedControlController* self, SongCore::SongLoader::CustomBeatmapLevel* customLevel, GlobalNamespace::BeatmapKey const& beatmapKey);

MAKE_AUTO_HOOK_MATCH(
    StandardLevelDetailView_SetContent,
    static_cast<void (GlobalNamespace::StandardLevelDetailView::*)(
        ::GlobalNamespace::BeatmapLevel *level,
        ::GlobalNamespace::BeatmapDifficultyMask allowedBeatmapDifficultyMask,
        ::System::Collections::Generic::HashSet_1<
            ::GlobalNamespace::BeatmapCharacteristic>
            *notAllowedCharacteristics,
        ::GlobalNamespace::BeatmapDifficulty defaultDifficulty,
        ::System::Nullable_1<::GlobalNamespace::BeatmapCharacteristic>
            defaultBeatmapCharacteristic,
        ::GlobalNamespace::PlayerData *playerData)>(
        &GlobalNamespace::StandardLevelDetailView::SetContent),
    void, GlobalNamespace::StandardLevelDetailView *self,
    ::GlobalNamespace::BeatmapLevel *level,
    ::GlobalNamespace::BeatmapDifficultyMask allowedBeatmapDifficultyMask,
    ::System::Collections::Generic::HashSet_1<
        ::GlobalNamespace::BeatmapCharacteristic> *notAllowedCharacteristics,
    ::GlobalNamespace::BeatmapDifficulty defaultDifficulty,
    ::System::Nullable_1<::GlobalNamespace::BeatmapCharacteristic>
        defaultBeatmapCharacteristic,
    ::GlobalNamespace::PlayerData *playerData) {
  StandardLevelDetailView_SetContent(
      self, level, allowedBeatmapDifficultyMask, notAllowedCharacteristics,
      defaultDifficulty, defaultBeatmapCharacteristic, playerData);

  auto customLevel =
      i2c::try_cast<SongCore::SongLoader::CustomBeatmapLevel *>(level);
  if (!customLevel)
    return;

  SetCustomCharacteristicLabels(
      self->_beatmapCharacteristicSegmentedControlController, customLevel);
  SetCustomDifficultyLabels(self->_beatmapDifficultySegmentedControlController,
                            customLevel, self->beatmapKey);
}

// after characteristic is selected, we need to update the diff labels again
MAKE_AUTO_HOOK_MATCH(
    StandardLevelDetailView_HandleBeatmapCharacteristicSegmentedControlControllerDidSelectBeatmapCharacteristic,
    &GlobalNamespace::StandardLevelDetailView::HandleBeatmapCharacteristicSegmentedControlControllerDidSelectBeatmapCharacteristic,
    void,
    GlobalNamespace::StandardLevelDetailView* self,
::GlobalNamespace::BeatmapCharacteristicSegmentedControlController* controller,
::GlobalNamespace::BeatmapCharacteristic beatmapCharacteristic
) {
    StandardLevelDetailView_HandleBeatmapCharacteristicSegmentedControlControllerDidSelectBeatmapCharacteristic(
        self,
        controller,
        beatmapCharacteristic
    );

    auto customLevel = i2c::try_cast<SongCore::SongLoader::CustomBeatmapLevel*>(self->_beatmapLevel);
    if (!customLevel) return;

    SetCustomDifficultyLabels(self->_beatmapDifficultySegmentedControlController, customLevel, self->beatmapKey);
}

void SetCustomCharacteristicLabels(GlobalNamespace::BeatmapCharacteristicSegmentedControlController* self, SongCore::SongLoader::CustomBeatmapLevel* customLevel) {
    auto customSaveDataInfoOpt = customLevel->CustomSaveDataInfo;
    if (!customSaveDataInfoOpt) return;
    auto& customSaveDataInfo = customSaveDataInfoOpt->get();

    auto beatmapCharacteristics = ListW<GlobalNamespace::BeatmapCharacteristic>(self->_currentlyAvailableBeatmapCharacteristics);
    std::vector<TemporaryCharacteristicSegmentedControlData> cellData;
    auto success = !beatmapCharacteristics.empty();
    int selectedCellIdx = self->_segmentedControl->selectedCellNumber;
    auto characteristics = SongCore::Characteristics::get_instance();

    for (auto characteristic : beatmapCharacteristics) {
        auto characteristicInfoOpt = characteristics->GetCharacteristic(characteristic);
        if (!characteristicInfoOpt.has_value()) {
          success = false;
          break;
        }
        auto& characteristicInfo = *characteristicInfoOpt;

        INFO("Setting custom label for characteristic: {}", characteristicInfo.serializedName);
        
        auto characteristicDetailsOpt = customSaveDataInfo.TryGetCharacteristic(characteristicInfo.serializedName);
        if (!characteristicDetailsOpt.has_value()) {
          success = false;
          break;
        }
        auto& characteristicDetails = characteristicDetailsOpt->get();

        auto label = characteristicDetails.characteristicLabel.value_or(characteristicDetails.characteristicName);
        UnityEngine::Sprite* icon = characteristicInfo.icon.unchecked_ptr();
        if (characteristicDetails.characteristicIconImageFileName.has_value() && !characteristicDetails.characteristicIconImageFileName->empty()) {
            auto iconCache = SongCore::UI::IconCache::get_instance();
            if (iconCache) { // if iconcache instance exists, use it
                auto iconPath = std::filesystem::path(customLevel->get_customLevelPath()) / characteristicDetails.characteristicIconImageFileName.value();
                icon = iconCache->GetIconForPath(iconPath);
            }
        }

        cellData.emplace_back(
            characteristicInfo.sortingOrder,
            icon,
            label
        );
    }

    if (success) {
        ArrayW<HMUI::IconSegmentedControl::DataItem*> dataItems(cellData.size());
        for (int i = 0; auto& [_, icon, label] : cellData) {
            dataItems[i++] = HMUI::IconSegmentedControl::DataItem::New_ctor(
                icon, label, true
            );
        }

        self->_segmentedControl->SetData(dataItems);
        self->_segmentedControl->SelectCellWithNumber(selectedCellIdx);
    }
}

void SetCustomDifficultyLabels(GlobalNamespace::BeatmapDifficultySegmentedControlController* self, SongCore::SongLoader::CustomBeatmapLevel* customLevel, GlobalNamespace::BeatmapKey const& beatmapKey) {
    auto customSaveDataInfoOpt = customLevel->CustomSaveDataInfo;
    if (!customSaveDataInfoOpt) return;
    auto& customSaveDataInfo = customSaveDataInfoOpt->get();

    auto characteristics = SongCore::Characteristics::get_instance();
    if (!characteristics) {
      ERROR("Characteristics instance is null, cannot set custom difficulty labels");
      return;
    };

    auto characteristic = beatmapKey.characteristic;
    auto difficulties = ListW<GlobalNamespace::BeatmapDifficulty>(self->_difficulties);
    auto labels = ListW<StringW>::New();

    auto success = !difficulties.empty();
    int selectedCellIdx = self->_difficultySegmentedControl->selectedCellNumber;

    auto characteristicInfo = characteristics->GetCharacteristic(characteristic);
    auto const &serializedName = characteristicInfo->serializedName;
    for (auto difficulty : difficulties) {
        auto difficultyDetailsOpt = customSaveDataInfo.TryGetCharacteristicAndDifficulty(serializedName, difficulty);
        if (!difficultyDetailsOpt.has_value()) { success = false; break; }

        auto& difficultyDetails = difficultyDetailsOpt->get();
        if (difficultyDetails.customDiffLabel.has_value() && !difficultyDetails.customDiffLabel->empty()) {
            labels->Add(difficultyDetails.customDiffLabel.value());
        } else {
            labels->Add(GlobalNamespace::BeatmapDifficultyMethods::Name(difficulty));
        }
    }

    if (success) { // we found labels
        self->_difficultySegmentedControl->SetTexts(labels->i___System__Collections__Generic__IReadOnlyList_1_T_(), nullptr);
        self->_difficultySegmentedControl->SelectCellWithNumber(selectedCellIdx);
    }
}
