#include "Overrides/OneSaberOverride.hpp"
#include "songcore_rs.h"

DEFINE_TYPE(SongCore::Overrides, OneSaberOverride);

void SongCore::Overrides::OneSaberOverride::ctor(Zenject::DiContainer* container) {
    songcore_rs_one_saber_override_init(this, container);
}
