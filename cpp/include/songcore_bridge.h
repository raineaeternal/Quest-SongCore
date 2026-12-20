#pragma once

// The only C++ the Rust crates call into. Declared again in
// rust/songcore/src/bridge.rs; keep the two in sync.

#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

#include "beatsaber-hook/api.hpp"

// What a CustomBeatmapLevel is made of. One save data is null.
struct sc_level_args {
    char const* folder;
    void* save_data_v2; // SongCore::CustomJSONData::CustomLevelInfoSaveDataV2
    void* save_data_v4; // SongCore::CustomJSONData::CustomBeatmapLevelSaveDataV4
    void* level_data;   // GlobalNamespace::FileSystemBeatmapLevelData
    Il2CppString* id;
    Il2CppString* song_name;
    Il2CppString* song_sub_name;
    Il2CppString* song_author;
    Il2CppArray* mappers;
    Il2CppArray* lighters;
    float bpm;
    float loudness;
    float time_offset;
    float preview_start;
    float preview_duration;
    float duration;
    void* preview;    // GlobalNamespace::FileSystemPreviewMediaData
    void* basic_data; // the BeatmapLevel constructor's dictionary
};

extern "C" {
// What only C++ can do, because it works with SongCore's own custom types.

// These take the game's save data and the JSON it came from, and return the
// custom one. Null after logging an error.
void* sc_custom_save_data_v3(void* data, Il2CppString* json);
void* sc_custom_save_data_v4(void* data, Il2CppString* json);
void* sc_new_level(sc_level_args const* args);
// A CustomBeatmapLevel's IBeatmapLevelData. Null if `level` is not one.
void* sc_custom_level_data(void* level);

// Startup: il2cpp helpers, custom-types registration and BSML.
void sc_install() noexcept;

// A loaded level. `path` is the folder or zip it came from, not NUL-terminated.
struct sc_song {
    char const* path;
    size_t path_length;
    bool wip;
    void* level; // SongCore::SongLoader::CustomBeatmapLevel
};
// What `owner`, a RuntimeSongLoader, has to do at each step.
void sc_songs_will_refresh(void* owner);
// `loaded` of the `total` levels are already loaded.
void sc_songs_found(void* owner, size_t loaded, size_t total);
// One more level was tried. Called from several threads at once.
void sc_song_loaded(void* owner);
// The refresh is done. `songs` is every level, with the WIP ones last.
void sc_songs_loaded(void* owner, sc_song const* songs, size_t count);
void sc_song_will_be_deleted(void* owner, sc_song const* song);
void sc_song_deleted(void* owner, sc_song const* song);

// The loader's packs and repository, and what it is doing.
void sc_refresh_level_packs(void* owner);
void* sc_custom_level_pack(void* owner);       // CustomLevelPack
void* sc_custom_wip_level_pack(void* owner);   // CustomLevelPack
void* sc_repository(void* owner);              // CustomBeatmapLevelsRepository
bool sc_are_songs_refreshing(void* owner);
bool sc_are_songs_loaded(void* owner);
float sc_load_progress(void* owner);

// lapiz, see rust/songcore/src/zenject.rs. `location` is a
// Lapiz::Zenject::Location; `service` one of these, which map to the C++
// classes of the same names. Keep in sync with rust/songcore/src/zenject.rs.
enum sc_service {
    SC_SERVICE_LEVEL_LOADER,
    SC_SERVICE_RUNTIME_SONG_LOADER,
    SC_SERVICE_ICON_CACHE,
    SC_SERVICE_NAVIGATION_CONTROLLER_UPDATER,
    SC_SERVICE_PLAY_BUTTONS_UPDATER,
    SC_SERVICE_REQUIREMENTS_LIST_MANAGER,
    SC_SERVICE_COLORS_OPTIONS,
    SC_SERVICE_PROGRESS_BAR,
    SC_SERVICE_DELETE_LEVEL_BUTTON,
    SC_SERVICE_REFRESH_SONG_BUTTON,
    SC_SERVICE_LEVEL_SELECT,
    SC_SERVICE_ROTATION_SPAWN_LINES_OVERRIDE,
    SC_SERVICE_ONE_SABER_OVERRIDE,
};
void sc_zenject_install(int32_t location, void (*install)(void* context, Il2CppObject* container), void* context);
void sc_zenject_bind(Il2CppObject* container, int32_t service);

// BSML::MainThreadScheduler, see rust/songcore/src/main_thread.rs.
// `sc_is_main_thread` compares against the thread that ran `sc_install`.
void sc_main_thread_schedule(void (*run)(void* context), void* context);
void sc_main_thread_schedule_until(bool (*until)(void* context), void (*run)(void* context), void* context);
bool sc_is_main_thread();

// BSML::Lite::ArrayToSprite. Null on failure.
Il2CppObject* sc_sprite_from_array(uint8_t const* data, size_t length);

// IconCache::GetIconForPath, so Rust hooks get the custom characteristic icons.
// Null without the service or when the file does not load.
Il2CppObject* sc_icon_for_path(char const* path);
}
