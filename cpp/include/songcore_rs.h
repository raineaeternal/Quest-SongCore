#pragma once

// C ABI of the song_load_rs crate. Keep in sync with rust/song_load_rs/src/ffi.rs.

#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

typedef void (*songcore_rs_missing_file)(uint8_t const* path, size_t len);

typedef struct {
    char const* beatmap;
    char const* lightshow;
} songcore_rs_difficulty_files;

// `out` receives 40 uppercase hex characters and a null terminator.
bool songcore_rs_hash_v2(char const* level, char const* const* beatmaps, size_t count,
                         songcore_rs_missing_file missing, char* out);
bool songcore_rs_hash_v4(char const* level, char const* audio,
                         songcore_rs_difficulty_files const* difficulties, size_t count,
                         songcore_rs_missing_file missing, char* out);

// Ogg, then WAV. False if the file is neither.
bool songcore_rs_song_length(char const* file, float* seconds);

#ifdef __cplusplus
}
#endif
