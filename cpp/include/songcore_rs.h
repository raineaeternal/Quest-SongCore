#pragma once

// The Rust functions C++ calls. Keep in sync with rust/songcore/src/ffi.rs.
// Mods use SongCore's public C ABI in shared/songcore.h, not these.

#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

#include "beatsaber-hook/stringw.hpp"

// The classes named below. Everything crossing is a pointer, and every caller
// already includes the real headers for what it passes, so these only declare.

namespace GlobalNamespace {
class AppStaticSettingsSO;
class AudioClipAsyncLoader;
class BeatmapCharacteristicCollection;
class BeatmapLevel;
class BeatmapLevelPack;
class EnvironmentsListModel;
class SpriteAsyncLoader;
}

namespace SongCore::CustomJSONData {
class CustomBeatmapLevelSaveDataV4;
class CustomLevelInfoSaveDataV2;
}

namespace SongCore::SongLoader {
class CustomBeatmapLevel;
class CustomBeatmapLevelsRepository;
class RuntimeSongLoader;
}

extern "C" {

// The settings C++ uses. Setting one saves the file.
typedef enum {
    SONGCORE_RS_NOTE_COLORS,
    SONGCORE_RS_OBSTACLE_COLORS,
    SONGCORE_RS_ENVIRONMENT_COLORS,
    SONGCORE_RS_DISABLE_ONE_SABER_OVERRIDE,
} songcore_rs_setting;
bool songcore_rs_setting_get(songcore_rs_setting setting);
void songcore_rs_setting_set(songcore_rs_setting setting, bool value);

// The folders levels are loaded from, either the WIP ones or the others. `sink`
// is called for each, and must not change the settings.
typedef void (*songcore_rs_path_sink)(void* context, char const* path);
void songcore_rs_level_paths_get(bool wip, songcore_rs_path_sink sink, void* context);
// The one where new levels go. Calls `sink` once.
void songcore_rs_level_path_preferred(bool wip, songcore_rs_path_sink sink, void* context);
void songcore_rs_level_path_add(char const* path, bool wip);
void songcore_rs_level_path_remove(char const* path, bool wip);

// What the mods support. Case and whitespace are ignored. Text is not
// NUL-terminated. Mods register through the C ABI; these are for checking.
bool songcore_rs_capability_is_registered(char const* capability, size_t length);

// Which mods keep the play button disabled. The texts are valid during the
// call. Subscriptions run on whatever thread changed the list.
typedef struct {
    char const* mod_id;
    size_t mod_id_length;
    char const* reason;
    size_t reason_length;
} songcore_rs_disabling_mod;
typedef void (*songcore_rs_disabling_mods_sink)(void* context, songcore_rs_disabling_mod const* mods, size_t count);
void songcore_rs_play_button_disabling_mods(songcore_rs_disabling_mods_sink sink, void* context);
uint64_t songcore_rs_on_play_button_disabling_mods_changed(songcore_rs_disabling_mods_sink callback, void* context);
bool songcore_rs_off_play_button_disabling_mods_changed(uint64_t subscription);

// What the level being played forces on the gameplay scene. Rust owns this
// state; the C++ Zenject bindings in cpp/src/Overrides push what the level's
// save data says once as the scene is set up, and the Rust hooks read it.
// `active` is false when no level overrides the saber count. The lines always
// show for a level that is not custom, as in the base game.
void songcore_rs_one_saber_override(bool active, bool one_saber);
void songcore_rs_note_spawn_lines(bool level_is_custom, bool show_lines);

// The game objects level loading needs, none of them null.
struct songcore_rs_loader {
    GlobalNamespace::SpriteAsyncLoader* sprites;
    GlobalNamespace::AudioClipAsyncLoader* clips;
    GlobalNamespace::EnvironmentsListModel* environments;
};

// All of these return null after logging why. `folder` is the level's folder,
// and `level` is a folder or a zip. A zipped level's customLevelPath is its
// temporary unpacked folder.
SongCore::CustomJSONData::CustomLevelInfoSaveDataV2* songcore_rs_save_data_v3(char const* folder);
SongCore::CustomJSONData::CustomBeatmapLevelSaveDataV4* songcore_rs_save_data_v4(char const* folder);
SongCore::SongLoader::CustomBeatmapLevel* songcore_rs_load_level(songcore_rs_loader const* loader, char const* level, bool wip);
SongCore::SongLoader::CustomBeatmapLevel* songcore_rs_load_level_v3(songcore_rs_loader const* loader, char const* folder, bool wip, SongCore::CustomJSONData::CustomLevelInfoSaveDataV2* save_data);
SongCore::SongLoader::CustomBeatmapLevel* songcore_rs_load_level_v4(songcore_rs_loader const* loader, char const* folder, bool wip, SongCore::CustomJSONData::CustomBeatmapLevelSaveDataV4* save_data);

// The loaded levels. `done` is called once with `context`, from another thread.
typedef void (*songcore_rs_done)(void* context);
// Loads new levels, or all of them again if `full`. If `path` is not null, this
// instead reloads only the levels in that folder and forgets those that are gone.
// Runs after a refresh that is already running, together with others requested
// meanwhile. `owner` must keep what is in `loader` alive. Rust runs the public
// song events around the work.
void songcore_rs_songs_refresh(SongCore::SongLoader::RuntimeSongLoader* owner, songcore_rs_loader const* loader, bool full, char const* path, songcore_rs_done done, void* context);
// Deletes the level loaded from `path`, or whose folder it is, and its files.
void songcore_rs_song_delete(SongCore::SongLoader::RuntimeSongLoader* owner, char const* path, songcore_rs_done done, void* context);
// Forgets every level, without deleting any files.
void songcore_rs_songs_clear(void);
// Passes every level to `sink`, with the WIP ones last.
typedef void (*songcore_rs_song_sink)(void* context, SongCore::SongLoader::CustomBeatmapLevel* level, bool wip);
void songcore_rs_songs_get(songcore_rs_song_sink sink, void* context);
// These return null if there is no such level. Case is ignored in IDs and hashes.
SongCore::SongLoader::CustomBeatmapLevel* songcore_rs_song_by_path(char const* path);
SongCore::SongLoader::CustomBeatmapLevel* songcore_rs_song_by_id(char const* id, size_t length);
SongCore::SongLoader::CustomBeatmapLevel* songcore_rs_song_by_hash(char const* hash, size_t length);

// Rust owns the characteristics (rust/songcore/src/characteristics.rs). The
// C++ LevelLoader hands it the game's objects once Zenject has them.
void songcore_rs_characteristics_init(GlobalNamespace::BeatmapCharacteristicCollection* collection, GlobalNamespace::AppStaticSettingsSO* appStaticSettings);
// The characteristic of this serialized name, custom ones included. False
// when unknown. Only for the frozen LevelLoader paths.
typedef struct {
    int32_t sorting_order;
    bool contains_rotation_events;
    char serialized_name[128]; // NUL-terminated, empty when the name did not fit
} songcore_rs_characteristic_info;
bool songcore_rs_characteristic_by_serialized_name(char const* name, size_t length, songcore_rs_characteristic_info* out);
// Copies the serialized name of the characteristic with this value, custom
// ones included, as NUL-terminated UTF-8. False when unknown or too small.
bool songcore_rs_characteristic_name(int32_t characteristic, char* out, size_t out_length);

// The C++ LevelSelect watcher reports each selection; Rust works out the
// custom level's parts and runs the public event. `key` is the detail view's
// BeatmapKey, read for the call.
struct songcore_rs_beatmap_key {
    int32_t characteristic;
    int32_t difficulty;
    StringW level_id;
    int32_t gameplay_type;
};
void songcore_rs_level_selected(GlobalNamespace::BeatmapLevelPack* level_pack, GlobalNamespace::BeatmapLevel* beatmap_level, songcore_rs_beatmap_key const* key);

// What the C++ RuntimeSongLoader::RefreshLevelPacks reports at its two steps,
// so Rust can run the public pack events.
void songcore_rs_packs_will_refresh(SongCore::SongLoader::CustomBeatmapLevelsRepository* repository);
void songcore_rs_packs_refreshed(SongCore::SongLoader::CustomBeatmapLevelsRepository* repository);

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
