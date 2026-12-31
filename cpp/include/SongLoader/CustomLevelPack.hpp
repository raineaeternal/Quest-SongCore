#pragma once

#include "custom-types/macros.hpp"
#include "GlobalNamespace/BeatmapLevelPack.hpp"

// A class of its own so that SongCore can tell its packs from the game's.
// rust/songcore/src/songs/packs.rs sets the levels.
DECLARE_CLASS_CODEGEN(SongCore::SongLoader, CustomLevelPack, GlobalNamespace::BeatmapLevelPack) {
    DECLARE_CTOR(ctor, StringW packId, StringW packName, UnityEngine::Sprite* coverImage);
};
