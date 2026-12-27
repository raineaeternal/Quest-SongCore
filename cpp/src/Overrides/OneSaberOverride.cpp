#include "Overrides/OneSaberOverride.hpp"
#include "SongLoader/CustomBeatmapLevel.hpp"
#include "CustomJSONData.hpp"
#include "logging.hpp"
#include "songcore_rs.h"
#include "GlobalNamespace/GameplayCoreSceneSetupData.hpp"

DEFINE_TYPE(SongCore::Overrides, OneSaberOverride);

namespace SongCore::Overrides {

namespace {
    // Rust owns the characteristic lists, see rust/songcore/src/characteristics.rs.
    std::string CharacteristicName(GlobalNamespace::BeatmapCharacteristic characteristic) {
        char name[128];
        if (!songcore_rs_characteristic_name(static_cast<int32_t>(characteristic), name, sizeof name)) {
            WARNING("Unknown characteristic {}", static_cast<int32_t>(characteristic));
            return {};
        }
        return name;
    }
}

    void OneSaberOverride::ctor(Zenject::DiContainer* container) {
        // Rust owns what the hooks read, so push what this level says. See rust/songcore/src/overrides.rs.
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
        auto characteristicName = CharacteristicName(beatmapKey.characteristic);
        if (characteristicName.empty()) return;
        auto difficultyDataOpt = customSaveDataInfo.TryGetCharacteristicAndDifficulty(characteristicName, beatmapKey.difficulty);
        if (!difficultyDataOpt.has_value()) return;

        auto& difficultyData = difficultyDataOpt->get();
        if (!difficultyData.oneSaber.has_value()) return;

        songcore_rs_one_saber_override(true, difficultyData.oneSaber.value());
    }

    void OneSaberOverride::Dispose() {
        songcore_rs_one_saber_override(false, false);
    }
}
