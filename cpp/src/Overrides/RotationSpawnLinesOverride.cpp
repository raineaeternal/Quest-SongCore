#include "Overrides/RotationSpawnLinesOverride.hpp"
#include "SongLoader/CustomBeatmapLevel.hpp"
#include "GlobalNamespace/BeatmapCharacteristicSO.hpp"
#include "CustomJSONData.hpp"
#include "SongLoader/CustomBeatmapLevel.hpp"
#include "GlobalNamespace/GameplayCoreSceneSetupData.hpp"
#include "Characteristics.hpp"
#include "songcore_rs.h"

DEFINE_TYPE(SongCore::Overrides, RotationSpawnLinesOverride);

namespace SongCore::Overrides {

    void RotationSpawnLinesOverride::ctor(Zenject::DiContainer* container, SongCore::Characteristics* characteristics) {
        // Rust owns what the hooks read, so push what this level says. See rust/songcore_qmod/src/overrides.rs.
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

        auto levelDetailsOpt = customSaveDataInfo.TryGetCharacteristicAndDifficulty(characteristics->GetCharacteristic(beatmapKey.characteristic)->serializedName, difficulty);
        if (!levelDetailsOpt.has_value()) return;

        auto& levelDetails = levelDetailsOpt->get();
        songcore_rs_note_spawn_lines(true, levelDetails.showRotationNoteSpawnLines.value_or(true));
    }

    void RotationSpawnLinesOverride::Dispose() {
        songcore_rs_note_spawn_lines(false, true);
    }
}
