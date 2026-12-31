#pragma once

#include "common.h"

// Default visibility, however the mod is compiled; see shared/common.h.
#pragma GCC visibility push(default)

#ifdef __cplusplus
extern "C" {
#endif

// A loaded custom level. It never changes: when its files do, another level replaces
// it. Those that SongCore gives you are borrowed, either for the callback or from a
// library. To keep one longer, hold it with songcore_level_retain, and release it with
// songcore_level_release.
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

// Every custom level at one moment. It never changes: a refresh that finds changes makes
// a new one. So the answers of one library always fit together.
typedef struct songcore_library songcore_library;

// The current library, held for you until songcore_library_release. Null until the
// first refresh of the game is done.
songcore_library const* songcore_library_current(void);
// Holds a library that a callback got.
songcore_library const* songcore_library_retain(songcore_library const* library);
void songcore_library_release(songcore_library const* library);

// The levels are borrowed from the library. Those that are not WIP come first.
void songcore_library_levels(songcore_library const* library, songcore_visit_levels visit, void* user);
// These return null if there is no such level. IDs and hashes ignore case.
songcore_level const* songcore_library_by_id(songcore_library const* library, SongCoreStr id);
// A WIP level wins over a normal one with the same hash.
songcore_level const* songcore_library_by_hash(songcore_library const* library, SongCoreStr hash);
songcore_level const* songcore_library_by_path(songcore_library const* library, SongCoreStr path);

#ifdef __cplusplus
}
#endif

#pragma GCC visibility pop
