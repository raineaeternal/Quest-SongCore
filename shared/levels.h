#pragma once

#include "common.h"

// Default visibility, however the mod is compiled; see shared/common.h.
#pragma GCC visibility push(default)

#ifdef __cplusplus
extern "C" {
#endif

// Owned by the caller. Free it with songcore_completion_free.
typedef struct songcore_completion songcore_completion;

bool songcore_completion_is_done(songcore_completion const* completion);
// Blocks until the work is done. Do not call it on the main thread.
void songcore_completion_wait(songcore_completion const* completion);
void songcore_completion_free(songcore_completion* completion);

// A loaded custom level. Levels given to callbacks are borrowed for the
// callback. Functions named "by" return a held level or null. Release a held
// level with songcore_level_release.
typedef struct songcore_level songcore_level;

typedef void (*songcore_visit_levels)(void* user, songcore_level const* const* levels, size_t count);

songcore_level const* songcore_level_retain(songcore_level const* level);
void songcore_level_release(songcore_level const* level);
SongCoreStr songcore_level_path(songcore_level const* level);
SongCoreStr songcore_level_id(songcore_level const* level);
SongCoreStr songcore_level_hash(songcore_level const* level);
// The text of the level's Info.dat.
SongCoreStr songcore_level_info(songcore_level const* level);
bool songcore_level_is_wip(songcore_level const* level);
// 2 for a V2 or V3 Info.dat, 4 for V4.
int32_t songcore_level_info_version(songcore_level const* level);
songcore_beatmap_level* songcore_level_beatmap_level(songcore_level const* level);
// Made by the first call. Null if that fails.
songcore_beatmap_level_data* songcore_level_beatmap_level_data(songcore_level const* level);

#ifdef __cplusplus
}
#endif

#pragma GCC visibility pop
