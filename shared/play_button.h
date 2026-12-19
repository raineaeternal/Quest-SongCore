#pragma once

#include "common.h"

#ifdef __cplusplus
extern "C" {
#endif

typedef struct {
    songcore_str mod_id;
    songcore_str reason;
} songcore_disabling_mod;

typedef void (*songcore_visit_disabling_mods)(void* user, songcore_disabling_mod const* mods, size_t count);

void songcore_disable_play_button(songcore_str mod_id, songcore_str reason);
void songcore_enable_play_button(songcore_str mod_id);
void songcore_play_button_disabling_mods(songcore_visit_disabling_mods visit, void* user);
uint64_t songcore_on_play_button_disabling_mods_changed(songcore_visit_disabling_mods callback, void* user);
bool songcore_off_play_button_disabling_mods_changed(uint64_t subscription);

#ifdef __cplusplus
}
#endif
