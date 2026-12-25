#pragma once

#include "common.h"
#include "levels.h"

// Default visibility, however the mod is compiled; see shared/common.h.
#pragma GCC visibility push(default)

#ifdef __cplusplus
extern "C" {
#endif

typedef enum {
    // Finds new levels, and forgets those that are gone. Other known levels are not
    // checked for changes, except WIP ones.
    SONGCORE_SCOPE_NEW = 0,
    // Also loads known levels again if they changed. Slower.
    SONGCORE_SCOPE_CHANGED = 1,
} songcore_scope;

typedef enum {
    SONGCORE_DONE = 0,
    SONGCORE_FAILED = 1,
    // The game ended first, for example in a soft restart.
    SONGCORE_CANCELLED = 2,
} songcore_result;

// Runs once on the main thread, after the game has the levels. If the game is ending, or a
// level is deleted before it started, it runs during the call, with SONGCORE_CANCELLED or
// SONGCORE_FAILED.
// TODO: Decide whether to guarantee the main thread, see songs/events.rs.
typedef void (*songcore_done)(void* user, songcore_result result);

// These work in the background, from any thread. `done` may be null. Requests during a
// refresh become one refresh after it.
//
// You can refresh before the game starts, for example when your mod loads. `done` then runs
// after the first refresh, which loads every level.
void songcore_refresh(songcore_scope scope, songcore_done done, void* user);
// Checks only these folders, which are levels or have some in them, for new, changed
// and missing levels. The fastest way if you know what you changed. They must be in the
// level folders below.
void songcore_refresh_folders(SongCoreStr const* paths, size_t count, songcore_done done, void* user);
// Also deletes the level's files. Fails if some are left.
void songcore_delete_level(songcore_level const* level, songcore_done done, void* user);

// Subscribe whenever you like, also before the game starts. A subscription lasts until
// you end it, also through a soft restart. These run on the main thread.
// TODO: Decide whether to guarantee the main thread, see songs/events.rs.
//
// SongCore also refreshes the WIP levels by itself every few seconds. Of that you only
// get library_changed, if anything changed.
uint64_t songcore_on_refresh_started(void (*callback)(void* user), void* user);
bool songcore_off_refresh_started(uint64_t subscription);
// After library_changed, if that runs too.
uint64_t songcore_on_refresh_ended(songcore_done callback, void* user);
bool songcore_off_refresh_ended(uint64_t subscription);

// All of it is borrowed for the callback.
typedef struct {
    songcore_library const* library;
    // New, or loaded again.
    songcore_level const* const* added;
    size_t added_count;
    // Gone, or replaced by one in `added`.
    songcore_level const* const* removed;
    size_t removed_count;
} songcore_library_change;

// After the game has the levels. Not after a refresh that found no changes, except for
// the first one. Nothing is added or removed if only the level packs of mods changed.
uint64_t songcore_on_library_changed(
    void (*callback)(void* user, songcore_library_change const* change), void* user);
bool songcore_off_library_changed(uint64_t subscription);
// Its files still exist.
uint64_t songcore_on_level_will_be_deleted(void (*callback)(void* user, songcore_level const* level), void* user);
bool songcore_off_level_will_be_deleted(uint64_t subscription);

// Shows a pack next to SongCore's own, from the next frame until it is removed, also
// after a refresh or a soft restart. SongCore keeps it alive. To show other levels in it,
// change them on the main thread, and then remove and add it.
void songcore_add_level_pack(songcore_beatmap_level_pack* pack);
void songcore_remove_level_pack(songcore_beatmap_level_pack* pack);

void songcore_preferred_level_path(songcore_visit_str visit, void* user);
void songcore_preferred_wip_level_path(songcore_visit_str visit, void* user);
void songcore_root_level_paths(songcore_visit_str visit, void* user);
void songcore_root_wip_level_paths(songcore_visit_str visit, void* user);
void songcore_add_level_path(SongCoreStr path, bool wip);
void songcore_remove_level_path(SongCoreStr path, bool wip);

// Whether a refresh that a mod or the player asked for is running or queued.
bool songcore_are_songs_refreshing(void);
// From 0 to 1, and 0 without levels.
float songcore_load_progress(void);

#ifdef __cplusplus
}
#endif

#pragma GCC visibility pop
