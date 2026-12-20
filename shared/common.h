#pragma once

// Types shared by SongCore's C ABI. Keep in sync with rust/songcore/src/api.rs.
//
// Strings are UTF-8 and not null-terminated. A songcore_str passed in is read
// during the call. A songcore_str passed out is valid until the call or the
// callback returns, except the strings of a held songcore_level, which are
// valid while the level is held.
//
// il2cpp objects cross as one of these, each a pointer to the class its name
// says. C++ casts it to the bs-cordl type; C passes it straight through.
typedef struct songcore_il2cpp_string songcore_il2cpp_string; // System.String
typedef struct songcore_sprite songcore_sprite; // UnityEngine.Sprite
typedef struct songcore_beatmap_level songcore_beatmap_level; // GlobalNamespace.BeatmapLevel
typedef struct songcore_beatmap_level_data songcore_beatmap_level_data; // FileSystemBeatmapLevelData
typedef struct songcore_beatmap_level_pack songcore_beatmap_level_pack; // GlobalNamespace.BeatmapLevelPack
typedef struct songcore_beatmap_levels_repository songcore_beatmap_levels_repository;
typedef struct songcore_characteristic_so songcore_characteristic_so; // BeatmapCharacteristicSO
//
// Events return a subscription handle, never 0. They can run on any thread
// unless stated otherwise.

#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

typedef struct {
    char const* data;
    size_t len;
} songcore_str;

typedef enum {
    SONGCORE_REGISTERED = 0,
    SONGCORE_UNREGISTERED = 1,
} songcore_event_kind;

typedef void (*songcore_visit_str)(void* user, songcore_str value);

#ifdef __cplusplus
}
#endif
