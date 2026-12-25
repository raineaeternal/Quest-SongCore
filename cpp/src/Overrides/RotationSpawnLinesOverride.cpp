#include "Overrides/RotationSpawnLinesOverride.hpp"
#include "songcore_rs.h"

DEFINE_TYPE(SongCore::Overrides, RotationSpawnLinesOverride);

void SongCore::Overrides::RotationSpawnLinesOverride::ctor(Zenject::DiContainer* container) {
    songcore_rs_rotation_spawn_lines_override_init(this, container);
}
