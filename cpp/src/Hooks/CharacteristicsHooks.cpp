#include "hooking.hpp"
#include "logging.hpp"

#include "GlobalNamespace/BeatmapCharacteristicCollection.hpp"
#include "SongCore.hpp"

// characteristic used if none is found
#define MISSING_CHARACTERISTIC "MissingCharacteristic"

// TODO: port to Rust. Blocked: the fallback comes from the C++ Characteristics registry, which
// Rust has no copy of, and the SO looked up is held in its C++ CharacteristicInfo. Moving this
// needs the registry in Rust first.

MAKE_AUTO_HOOK_MATCH(BeatmapCharacteristicCollection_GetBeatmapCharacteristicBySerializedName, &GlobalNamespace::BeatmapCharacteristicCollection::GetBeatmapCharacteristicBySerializedName, UnityW<GlobalNamespace::BeatmapCharacteristicSO>, GlobalNamespace::BeatmapCharacteristicCollection* self, StringW serializedName) {
    auto result = BeatmapCharacteristicCollection_GetBeatmapCharacteristicBySerializedName(self, serializedName);
    if (!result) {
        std::string cppSerializedName(serializedName);
        INFO("GetBeatmapCharacteristicBySerializedName failed to find characteristic with serialized name '{}'", cppSerializedName);
        if (auto info = SongCore::API::Characteristics::GetCharacteristicBySerializedName(cppSerializedName)) {
            result = info->characteristicSO.ptr();
        }
        if (!result) {
            WARNING("GetBeatmapCharacteristicBySerializedName STILL failed to find characteristic with serialized name '{}', returning '{}' instead!", cppSerializedName, MISSING_CHARACTERISTIC);
            if (auto info = SongCore::API::Characteristics::GetCharacteristicBySerializedName(MISSING_CHARACTERISTIC)) {
                result = info->characteristicSO.ptr();
            }
        }
    }

    return result;
}
