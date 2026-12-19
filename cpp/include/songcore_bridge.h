#pragma once

// The only C++ the Rust crates call into. Declared again in
// rust/songcore_qmod/src/bridge.rs; keep the two in sync.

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
// SongCore state and types that only have a C++ interface.
bool sc_is_custom_level_pack(Il2CppObject* object);
// Returns whether the override is active and sets `one_saber` if so.
bool sc_one_saber_override(bool* one_saber);
void sc_note_spawn_lines(bool* level_is_custom, bool* show_lines);

// Looks up a characteristic by serialized name, custom ones included.
bool sc_characteristic(void* characteristics, char const* name, size_t length, int32_t* value, bool* rotates);
// These take the game's save data and the JSON it came from, and return the
// custom one. Null after logging an error.
void* sc_custom_save_data_v3(void* data, Il2CppString* json);
void* sc_custom_save_data_v4(void* data, Il2CppString* json);
void* sc_new_level(sc_level_args const* args);

// Update the copies the C++ API hands out, and run its events. `sanitized` is
// how the capability is stored.
void sc_capability_changed(char const* capability, size_t length, char const* sanitized, size_t sanitized_length, bool registered);
struct sc_disabling_mod {
    char const* mod_id;
    size_t mod_id_length;
    char const* reason;
    size_t reason_length;
};
void sc_play_button_changed(sc_disabling_mod const* mods, size_t count);

// Startup, in this order.
void sc_install() noexcept;
void sc_install_ui() noexcept;

// A loaded level. `path` is the folder or zip it came from, not NUL-terminated.
struct sc_song {
    char const* path;
    size_t path_length;
    bool wip;
    void* level; // SongCore::SongLoader::CustomBeatmapLevel
};
// What `owner`, a RuntimeSongLoader, has to do at each step. Those that run
// events wait for the main thread to have run them.
void sc_songs_will_refresh(void* owner);
// `loaded` of the `total` levels are already loaded.
void sc_songs_found(void* owner, size_t loaded, size_t total);
// One more level was tried. Called from several threads at once.
void sc_song_loaded(void* owner);
// The refresh is done. `songs` is every level, with the WIP ones last.
void sc_songs_loaded(void* owner, sc_song const* songs, size_t count);
void sc_song_will_be_deleted(void* owner, sc_song const* song);
void sc_song_deleted(void* owner, sc_song const* song);
}
