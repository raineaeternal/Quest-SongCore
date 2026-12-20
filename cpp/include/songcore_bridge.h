#pragma once

// The only C++ the Rust crates call into. Declared again in
// rust/songcore/src/bridge.rs; keep the two in sync. The same pointers cross,
// named there by the bs_cordl types and, for SongCore's own classes, by Rust's
// own description of them.

#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

#include "beatsaber-hook/api.hpp"
#include "beatsaber-hook/arrayw.hpp"
#include "beatsaber-hook/stringw.hpp"

#include "BeatmapLevelSaveDataVersion4/BeatmapLevelSaveData.hpp"
#include "GlobalNamespace/BeatmapBasicData.hpp"
#include "GlobalNamespace/BeatmapCharacteristic.hpp"
#include "GlobalNamespace/BeatmapDifficulty.hpp"
#include "GlobalNamespace/BeatmapLevel.hpp"
#include "GlobalNamespace/BeatmapLevelPack.hpp"
#include "GlobalNamespace/BeatmapLevelsRepository.hpp"
#include "GlobalNamespace/FileSystemBeatmapLevelData.hpp"
#include "GlobalNamespace/FileSystemPreviewMediaData.hpp"
#include "GlobalNamespace/GameplayType.hpp"
#include "GlobalNamespace/IBeatmapLevelData.hpp"
#include "GlobalNamespace/StandardLevelInfoSaveData.hpp"
#include "System/Collections/Generic/Dictionary_2.hpp"
#include "System/ValueTuple_3.hpp"
#include "UnityEngine/Sprite.hpp"
#include "Zenject/DiContainer.hpp"

namespace SongCore::CustomJSONData {
class CustomBeatmapLevelSaveDataV4;
class CustomLevelInfoSaveDataV2;
}

namespace SongCore::SongLoader {
class CustomBeatmapLevel;
class CustomBeatmapLevelsRepository;
class CustomLevelPack;
class RuntimeSongLoader;
}

/// The dictionary the BeatmapLevel constructor takes.
using sc_basic_data = System::Collections::Generic::Dictionary_2<
    System::ValueTuple_3<GlobalNamespace::GameplayType, GlobalNamespace::BeatmapCharacteristic, GlobalNamespace::BeatmapDifficulty>,
    GlobalNamespace::BeatmapBasicData*>;

// What a CustomBeatmapLevel is made of. One save data is null.
struct sc_level_args {
    char const* folder;
    SongCore::CustomJSONData::CustomLevelInfoSaveDataV2* save_data_v2;
    SongCore::CustomJSONData::CustomBeatmapLevelSaveDataV4* save_data_v4;
    GlobalNamespace::FileSystemBeatmapLevelData* level_data;
    StringW id;
    StringW song_name;
    StringW song_sub_name;
    StringW song_author;
    ArrayW<StringW> mappers;
    ArrayW<StringW> lighters;
    float bpm;
    float loudness;
    float time_offset;
    float preview_start;
    float preview_duration;
    float duration;
    GlobalNamespace::FileSystemPreviewMediaData* preview;
    sc_basic_data* basic_data;
};

extern "C" {
// What only C++ can do, because it works with SongCore's own custom types.

// These take the game's save data and the JSON it came from, and return the
// custom one. Null after logging an error.
SongCore::CustomJSONData::CustomLevelInfoSaveDataV2* sc_custom_save_data_v3(GlobalNamespace::StandardLevelInfoSaveData* data, StringW json);
SongCore::CustomJSONData::CustomBeatmapLevelSaveDataV4* sc_custom_save_data_v4(BeatmapLevelSaveDataVersion4::BeatmapLevelSaveData* data, StringW json);
SongCore::SongLoader::CustomBeatmapLevel* sc_new_level(sc_level_args const* args);
// A CustomBeatmapLevel's IBeatmapLevelData. Null if `level` is not one.
GlobalNamespace::IBeatmapLevelData* sc_custom_level_data(GlobalNamespace::BeatmapLevel* level);

// Startup: il2cpp helpers, custom-types registration and BSML.
void sc_install() noexcept;

// A loaded level. `path` is the folder or zip it came from, not NUL-terminated.
struct sc_song {
    char const* path;
    size_t path_length;
    bool wip;
    SongCore::SongLoader::CustomBeatmapLevel* level;
};

using sc_owner = SongCore::SongLoader::RuntimeSongLoader;

// What `owner` has to do at each step.
void sc_songs_will_refresh(sc_owner* owner);
// `loaded` of the `total` levels are already loaded.
void sc_songs_found(sc_owner* owner, size_t loaded, size_t total);
// One more level was tried. Called from several threads at once.
void sc_song_loaded(sc_owner* owner);
// The refresh is done. `songs` is every level, with the WIP ones last.
void sc_songs_loaded(sc_owner* owner, sc_song const* songs, size_t count);
void sc_song_will_be_deleted(sc_owner* owner, sc_song const* song);
void sc_song_deleted(sc_owner* owner, sc_song const* song);

// The loader's packs and repository, and what it is doing.
void sc_refresh_level_packs(sc_owner* owner);
SongCore::SongLoader::CustomLevelPack* sc_custom_level_pack(sc_owner* owner);
SongCore::SongLoader::CustomLevelPack* sc_custom_wip_level_pack(sc_owner* owner);
SongCore::SongLoader::CustomBeatmapLevelsRepository* sc_repository(sc_owner* owner);
bool sc_are_songs_refreshing(sc_owner* owner);
bool sc_are_songs_loaded(sc_owner* owner);
float sc_load_progress(sc_owner* owner);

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
void sc_zenject_install(int32_t location, void (*install)(void* context, Zenject::DiContainer* container), void* context);
void sc_zenject_bind(Zenject::DiContainer* container, int32_t service);

// BSML::MainThreadScheduler, see rust/songcore/src/main_thread.rs.
// `sc_is_main_thread` compares against the thread that ran `sc_install`.
void sc_main_thread_schedule(void (*run)(void* context), void* context);
void sc_main_thread_schedule_until(bool (*until)(void* context), void (*run)(void* context), void* context);
bool sc_is_main_thread();

// BSML::Lite::ArrayToSprite. Null on failure.
UnityEngine::Sprite* sc_sprite_from_array(uint8_t const* data, size_t length);

// IconCache::GetIconForPath, so Rust hooks get the custom characteristic icons.
// Null without the service or when the file does not load.
UnityEngine::Sprite* sc_icon_for_path(char const* path);
}
