#pragma once

// The Rust functions C++ calls. Keep in sync with rust/songcore_qmod/src/ffi.rs.

#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

extern "C" {

void songcore_rs_install_hooks(void);

// The settings C++ uses. Strings are UTF-8.
typedef struct {
    bool custom_song_note_colors;
    bool custom_song_obstacle_colors;
    bool custom_song_environment_colors;
    bool disable_one_saber_override;
    bool dont_show_songloader_warning_again;
    char const* const* level_paths;
    size_t level_path_count;
    char const* const* wip_level_paths;
    size_t wip_level_path_count;
} songcore_rs_config;

// Passes the settings to `sink`, which must copy what it keeps and must not
// call songcore_rs_config_set. The first call reads the file.
typedef void (*songcore_rs_config_sink)(void* context, songcore_rs_config const* config);
void songcore_rs_config_get(songcore_rs_config_sink sink, void* context);
// Changes the settings and saves the file. Settings not listed above are kept.
void songcore_rs_config_set(songcore_rs_config const* config);

// The song info cache. Loading returns false if it is missing or damaged.
bool songcore_rs_cache_load(void);
void songcore_rs_cache_save(void);

// Deletes the temporary copies of zipped levels. Call before loading levels.
void songcore_rs_clear_unpacked(void);

// What the mods support. Case and whitespace are ignored. Text is not
// NUL-terminated, here and for the play button.
void songcore_rs_capability_register(char const* capability, size_t length);
void songcore_rs_capability_unregister(char const* capability, size_t length);
bool songcore_rs_capability_is_registered(char const* capability, size_t length);

// Which mods keep the play button disabled.
void songcore_rs_play_button_disable(char const* mod_id, size_t mod_id_length, char const* reason, size_t reason_length);
void songcore_rs_play_button_enable(char const* mod_id, size_t mod_id_length);

// The game objects level loading needs, none of them null.
struct songcore_rs_loader {
    void* sprites;         // GlobalNamespace::SpriteAsyncLoader
    void* clips;           // GlobalNamespace::AudioClipAsyncLoader
    void* environments;    // GlobalNamespace::EnvironmentsListModel
    void* characteristics; // SongCore::Characteristics
};

// All of these return null after logging why. `folder` is the level's folder,
// save data is a CustomLevelInfoSaveDataV2 (v3) or CustomBeatmapLevelSaveDataV4
// (v4), and levels are CustomBeatmapLevel. `level` is a folder or a zip. A
// zipped level's customLevelPath is its temporary unpacked folder.
void* songcore_rs_save_data_v3(char const* folder);
void* songcore_rs_save_data_v4(char const* folder);
void* songcore_rs_load_level(songcore_rs_loader const* loader, char const* level, bool wip);
void* songcore_rs_load_level_v3(songcore_rs_loader const* loader, char const* folder, bool wip, void* save_data);
void* songcore_rs_load_level_v4(songcore_rs_loader const* loader, char const* folder, bool wip, void* save_data);

// The rest is only for the deprecated LevelLoader functions, and goes when they do.

// Passes a UTF-8 file to `sink` as UTF-16. Returns false if it cannot be read.
typedef void (*songcore_rs_text_sink)(void* context, char16_t const* text, size_t length);
bool songcore_rs_read_text(char const* file, songcore_rs_text_sink sink, void* context);
// The same for a level folder's info.dat.
bool songcore_rs_read_info(char const* folder, songcore_rs_text_sink sink, void* context);

typedef struct {
    char const* beatmap;
    char const* lightshow; // empty or null if there is none
} songcore_rs_difficulty_files;

// The files info.dat names, relative to `folder`.
typedef struct {
    char const* folder;
    char const* song;
    char const* cover;
    char const* audio_data; // null before V4
    songcore_rs_difficulty_files const* difficulties;
    size_t difficulty_count;
} songcore_rs_level_files;

// Whether every file exists.
bool songcore_rs_level_verify(songcore_rs_level_files const* files);
// `out` receives 40 uppercase hex characters and a null terminator.
bool songcore_rs_level_hash(songcore_rs_level_files const* files, char* out);
// Returns false if the length has to be worked out from the map. Pass the
// result to songcore_rs_level_set_length.
bool songcore_rs_level_length(songcore_rs_level_files const* files, float* seconds);
void songcore_rs_level_set_length(char const* folder, float seconds);

// Whether an info.dat version predates separate color override flags.
bool songcore_rs_has_legacy_color_overrides(char const* version);

}
