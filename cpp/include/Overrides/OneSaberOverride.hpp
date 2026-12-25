#pragma once

#include "custom-types/macros.hpp"
#include "System/Object.hpp"
#include "Zenject/DiContainer.hpp"

// Whether the level being played forces a saber count. Rust fills this in, and
// injects it into its hook. Rust declares the same class, so keep the fields the
// same as in rust/songcore/src/overrides.rs.
DECLARE_CLASS_CODEGEN(SongCore::Overrides, OneSaberOverride, System::Object) {
    DECLARE_CTOR(ctor, Zenject::DiContainer* container);

    public:
        bool active;
        bool oneSaber;
};

static_assert(sizeof(SongCore::Overrides::OneSaberOverride) == 24);
