#pragma once

#include "common.h"
#include "levels.h"

// Default visibility, however the mod is compiled; see shared/common.h.
#pragma GCC visibility push(default)

#ifdef __cplusplus
extern "C" {
#endif

// The layout of BeatmapKey.
typedef struct {
    int32_t characteristic;
    int32_t difficulty;
    songcore_il2cpp_string* level_id;
    int32_t gameplay_type;
} songcore_beatmap_key;

typedef struct {
    bool is_custom;
    bool is_wip;
    SongCoreStr level_id;
    // Empty when the level has no hash.
    SongCoreStr hash;
    // Can be null in the favourites and search views.
    songcore_beatmap_level_pack* level_pack;
    songcore_beatmap_level* beatmap_level;
    songcore_beatmap_key beatmap_key;
    // Null when the level is not custom.
    songcore_level const* custom_level;
    // The characteristic's serialized name, when the level's Info.dat has
    // details for the selected difficulty. Otherwise empty.
    SongCoreStr characteristic_name;
} songcore_level_selected;

// Runs on the main thread.
// TODO: Decide whether to guarantee the main thread, see songs/events.rs.
uint64_t songcore_on_level_was_selected(void (*callback)(void* user, songcore_level_selected const* selected),
                                        void* user);
bool songcore_off_level_was_selected(uint64_t subscription);

#ifdef __cplusplus
}
#endif

#pragma GCC visibility pop
