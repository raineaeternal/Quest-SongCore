#pragma once

#include "custom-types/macros.hpp"
#include "System/Object.hpp"

// Whether the map that the game is preparing must keep its obstacles unmerged.
// Only Rust uses it, so keep the fields the same as in
// rust/songcore/src/hooks/obstacle_merging.rs.
DECLARE_CLASS_CODEGEN(SongCore::Overrides, ObstacleMergingOverride, System::Object) {
    DECLARE_DEFAULT_CTOR();

    public:
        bool keep = false;
};

static_assert(sizeof(SongCore::Overrides::ObstacleMergingOverride) == 24);
