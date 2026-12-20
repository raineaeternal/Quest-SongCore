#include "Overrides/RotationSpawnLinesOverride.hpp"
#include "SongLoader/CustomBeatmapLevel.hpp"
#include "GlobalNamespace/BeatmapCharacteristicSO.hpp"
#include "CustomJSONData.hpp"
#include "SongLoader/CustomBeatmapLevel.hpp"
#include "GlobalNamespace/GameplayCoreSceneSetupData.hpp"
#include "logging.hpp"
#include "songcore_rs.h"

DEFINE_TYPE(SongCore::Overrides, RotationSpawnLinesOverride);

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

    void RotationSpawnLinesOverride::ctor(Zenject::DiContainer* container) {
        // Rust owns what the hooks read, so push what this level says. See rust/songcore/src/overrides.rs.
        songcore_rs_note_spawn_lines(false, true);

        auto sceneSetupData = container->TryResolve<GlobalNamespace::GameplayCoreSceneSetupData*>();
        if (!sceneSetupData) return;

        auto customLevel = i2c::try_cast<SongLoader::CustomBeatmapLevel*>(sceneSetupData->beatmapLevel);
        if (!customLevel) return;
        songcore_rs_note_spawn_lines(true, true);

        auto customSaveDataInfoOpt = customLevel->CustomSaveDataInfo;
        if (!customSaveDataInfoOpt) return;
        auto& customSaveDataInfo = customSaveDataInfoOpt->get();

        auto& beatmapKey = sceneSetupData->beatmapKey;
        auto difficulty = beatmapKey.difficulty;

        auto characteristicName = CharacteristicName(beatmapKey.characteristic);
        if (characteristicName.empty()) return;
        auto levelDetailsOpt = customSaveDataInfo.TryGetCharacteristicAndDifficulty(characteristicName, difficulty);
        if (!levelDetailsOpt.has_value()) return;

        auto& levelDetails = levelDetailsOpt->get();
        songcore_rs_note_spawn_lines(true, levelDetails.showRotationNoteSpawnLines.value_or(true));
    }

    void RotationSpawnLinesOverride::Dispose() {
        songcore_rs_note_spawn_lines(false, true);
    }
}
