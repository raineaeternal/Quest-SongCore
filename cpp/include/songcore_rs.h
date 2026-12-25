#pragma once

// The Rust functions C++ calls. Keep in sync with rust/songcore_ui/src/ffi.rs.
// Mods use SongCore's public C ABI in shared/songcore.h, not these. C++ here uses
// it too, for all it has.

#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

#include "beatsaber-hook/stringw.hpp"

// The classes named below. Everything crossing is a pointer, and every caller
// already includes the real headers for what it passes, so these only declare.

namespace GlobalNamespace {
class BeatmapLevel;
class BeatmapLevelPack;
}

namespace Zenject {
class DiContainer;
}

namespace SongCore::Overrides {
class OneSaberOverride;
class RotationSpawnLinesOverride;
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

// The state of the services that are custom types here. Rust mirrors the classes,
// so that it can resolve them and inject them into its hooks.

// The loader of a RuntimeSongLoader, from the App container. Null after logging
// an error. Free it once, when the object is collected.
typedef struct songcore_rs_song_loader songcore_rs_song_loader;
songcore_rs_song_loader const* songcore_rs_song_loader_new(Zenject::DiContainer* container);
void songcore_rs_song_loader_start(songcore_rs_song_loader const* loader);
void songcore_rs_song_loader_stop(songcore_rs_song_loader const* loader);
void songcore_rs_song_loader_free(songcore_rs_song_loader const* loader);

// These set the fields from the level that the GameCore container is for.
void songcore_rs_one_saber_override_init(SongCore::Overrides::OneSaberOverride* self, Zenject::DiContainer* container);
void songcore_rs_rotation_spawn_lines_override_init(SongCore::Overrides::RotationSpawnLinesOverride* self, Zenject::DiContainer* container);

// How many levels the refresh has tried, and how many there are.
void songcore_rs_song_counts(size_t* tried, size_t* total);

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

}
