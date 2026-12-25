#pragma once

#include "common.h"
#include "levels.h"

// Default visibility, however the mod is compiled; see shared/common.h.
#pragma GCC visibility push(default)

#ifdef __cplusplus
extern "C" {
#endif

// Returns a completion that is already done if the loader has not started.
songcore_completion* songcore_refresh_songs(bool full_refresh);
// Loads the levels in these folders again, and forgets those that are gone,
// without searching for others. Use it after adding, changing or removing a few
// levels. Each path is a level's folder, or a folder of them, in one of the root
// level paths and spelled like it. The events are those of any refresh, and
// songs_loaded still gets every level.
songcore_completion* songcore_update_levels(SongCoreStr const* paths, size_t count);
void songcore_refresh_level_packs(void);
songcore_completion* songcore_delete_song(SongCoreStr level_path);
songcore_completion* songcore_delete_level(songcore_level const* level);

// These run on the main thread.
uint64_t songcore_on_songs_will_refresh(void (*callback)(void* user), void* user);
bool songcore_off_songs_will_refresh(uint64_t subscription);
uint64_t songcore_on_songs_loaded(songcore_visit_levels callback, void* user);
bool songcore_off_songs_loaded(uint64_t subscription);
uint64_t songcore_on_custom_level_packs_will_refresh(
    void (*callback)(void* user, songcore_beatmap_levels_repository* repository), void* user);
bool songcore_off_custom_level_packs_will_refresh(uint64_t subscription);
uint64_t songcore_on_custom_level_packs_refreshed(
    void (*callback)(void* user, songcore_beatmap_levels_repository* repository), void* user);
bool songcore_off_custom_level_packs_refreshed(uint64_t subscription);
uint64_t songcore_on_song_will_be_deleted(void (*callback)(void* user, songcore_level const* level), void* user);
bool songcore_off_song_will_be_deleted(uint64_t subscription);
uint64_t songcore_on_song_deleted(void (*callback)(void* user), void* user);
bool songcore_off_song_deleted(uint64_t subscription);

void songcore_preferred_level_path(songcore_visit_str visit, void* user);
void songcore_preferred_wip_level_path(songcore_visit_str visit, void* user);
void songcore_root_level_paths(songcore_visit_str visit, void* user);
void songcore_root_wip_level_paths(songcore_visit_str visit, void* user);
void songcore_add_level_path(SongCoreStr path, bool wip);
void songcore_remove_level_path(SongCoreStr path, bool wip);

bool songcore_are_songs_refreshing(void);
bool songcore_are_songs_loaded(void);
float songcore_load_progress(void);
void songcore_all_levels(songcore_visit_levels visit, void* user);

// Null before the loader starts.
songcore_beatmap_level_pack* songcore_custom_level_pack(void);
songcore_beatmap_level_pack* songcore_custom_wip_level_pack(void);
songcore_beatmap_levels_repository* songcore_custom_beatmap_levels_repository(void);

songcore_level const* songcore_level_by_path(SongCoreStr level_path);
songcore_level const* songcore_level_by_id(SongCoreStr level_id);
songcore_level const* songcore_level_by_hash(SongCoreStr hash);
songcore_level const* songcore_level_by_function(bool (*predicate)(void* user, songcore_level const* level),
                                                 void* user);

#ifdef __cplusplus
}
#endif

#pragma GCC visibility pop
