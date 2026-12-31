#pragma once

#include "custom-types/macros.hpp"
#include "System/Object.hpp"
#include "Zenject/DiContainer.hpp"

// Whether the level being played hides its rotation spawn lines. As
// OneSaberOverride, also in rust/songcore/src/overrides.rs.
DECLARE_CLASS_CODEGEN(SongCore::Overrides, RotationSpawnLinesOverride, System::Object) {
    DECLARE_CTOR(ctor, Zenject::DiContainer* container);

    public:
        bool hide;
};

static_assert(sizeof(SongCore::Overrides::RotationSpawnLinesOverride) == 24);
