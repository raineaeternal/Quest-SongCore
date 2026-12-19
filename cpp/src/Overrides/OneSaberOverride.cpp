#include "Overrides/OneSaberOverride.hpp"
#include "SongLoader/CustomBeatmapLevel.hpp"
#include "CustomJSONData.hpp"
#include "Characteristics.hpp"
#include "songcore_rs.h"
#include "GlobalNamespace/GameplayCoreSceneSetupData.hpp"

DEFINE_TYPE(SongCore::Overrides, OneSaberOverride);

namespace SongCore::Overrides {

    void OneSaberOverride::ctor(Zenject::DiContainer* container, SongCore::Characteristics* characteristics) {
        // Rust owns what the hooks read, so push what this level says. See rust/songcore_qmod/src/overrides.rs.
        songcore_rs_one_saber_override(false, false);

        if (songcore_rs_setting_get(SONGCORE_RS_DISABLE_ONE_SABER_OVERRIDE)) return;

        auto sceneSetupData = container->TryResolve<GlobalNamespace::GameplayCoreSceneSetupData*>();
        if (!sceneSetupData) return;

        auto customLevel = i2c::try_cast<SongLoader::CustomBeatmapLevel*>(sceneSetupData->beatmapLevel);
        if (!customLevel) return;

        auto customSaveDataInfoOpt = customLevel->CustomSaveDataInfo;
        if (!customSaveDataInfoOpt) return;
        auto& customSaveDataInfo = customSaveDataInfoOpt->get();

        auto& beatmapKey = sceneSetupData->beatmapKey;
        auto difficultyDataOpt = customSaveDataInfo.TryGetCharacteristicAndDifficulty(characteristics->GetCharacteristic(beatmapKey.characteristic)->serializedName, beatmapKey.difficulty);
        if (!difficultyDataOpt.has_value()) return;

        auto& difficultyData = difficultyDataOpt->get();
        if (!difficultyData.oneSaber.has_value()) return;

        songcore_rs_one_saber_override(true, difficultyData.oneSaber.value());
    }

    void OneSaberOverride::Dispose() {
        songcore_rs_one_saber_override(false, false);
    }
}
