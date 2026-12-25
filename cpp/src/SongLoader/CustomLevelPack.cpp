#include "SongLoader/CustomLevelPack.hpp"

DEFINE_TYPE(SongCore::SongLoader, CustomLevelPack);

namespace SongCore::SongLoader {
    void CustomLevelPack::ctor(StringW packId, StringW packName, UnityEngine::Sprite* coverImage) {
        _ctor(packId, packName, packName, coverImage, coverImage,
              GlobalNamespace::PackBuyOption::DisableBuyOption, ArrayW<GlobalNamespace::BeatmapLevel*>::New(),
              GlobalNamespace::PlayerSensitivityFlag::Unknown, /* isDiscontinued */ false);
    }
}
