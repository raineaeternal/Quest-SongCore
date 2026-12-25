#pragma once

// Types shared by SongCore's C ABI. Keep in sync with rust/songcore/src/api.rs.

#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>
#ifdef __cplusplus
#include <string_view>
#endif

// These headers declare what libsongcore.so exports. A mod compiled with
// -fvisibility=hidden would make its references to them hidden too, and a
// hidden reference cannot bind to the library's exported definition. The
// declarations say default explicitly, so the flag costs nothing.
#pragma GCC visibility push(default)

#ifdef __cplusplus
extern "C" {
#endif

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

// Text is UTF-8 and not null-terminated. Passed in, it is read during the
// call. Passed out, it is valid until the call or the callback returns,
// except the strings of a held songcore_level, which are valid while the
// level is held. In C++ it is a std::string_view, both ways, by itself.
typedef struct SongCoreStr {
    char const* data;
    size_t len;
#ifdef __cplusplus
    constexpr SongCoreStr() noexcept : data(nullptr), len(0) {}
    constexpr SongCoreStr(char const* bytes, size_t length) noexcept : data(bytes), len(length) {}
    constexpr SongCoreStr(std::string_view text) noexcept : data(text.data()), len(text.size()) {}
    constexpr operator std::string_view() const noexcept { return {data, len}; }
#endif
} SongCoreStr;

typedef enum {
    SONGCORE_REGISTERED = 0,
    SONGCORE_UNREGISTERED = 1,
} songcore_event_kind;

typedef void (*songcore_visit_str)(void* user, SongCoreStr value);

#ifdef __cplusplus
}
#endif

#pragma GCC visibility pop
