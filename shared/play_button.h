#pragma once

#include "common.h"

// Default visibility, however the mod is compiled; see shared/common.h.
#pragma GCC visibility push(default)

#ifdef __cplusplus
extern "C" {
#endif

typedef struct {
    SongCoreStr mod_id;
    SongCoreStr reason;
} songcore_disabling_mod;

typedef void (*songcore_visit_disabling_mods)(void* user, songcore_disabling_mod const* mods, size_t count);

void songcore_disable_play_button(SongCoreStr mod_id, SongCoreStr reason);
void songcore_enable_play_button(SongCoreStr mod_id);
void songcore_play_button_disabling_mods(songcore_visit_disabling_mods visit, void* user);
uint64_t songcore_on_play_button_disabling_mods_changed(songcore_visit_disabling_mods callback, void* user);
bool songcore_off_play_button_disabling_mods_changed(uint64_t subscription);

#ifdef __cplusplus
}
#endif

#pragma GCC visibility pop
