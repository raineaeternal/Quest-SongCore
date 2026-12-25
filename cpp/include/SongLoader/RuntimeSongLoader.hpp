#pragma once

#include "custom-types/macros.hpp"
#include "System/IDisposable.hpp"
#include "System/Object.hpp"
#include "Zenject/DiContainer.hpp"
#include "Zenject/IInitializable.hpp"

#include "CustomBeatmapLevel.hpp"
#include "songcore.hpp"
#include "songcore_rs.h"

#include <memory>
#include <optional>
#include <string>
#include <string_view>
#include <vector>

namespace SongCore::SongLoader {
    struct RustSongLoaderDeleter {
        void operator()(songcore_rs_song_loader const* loader) const { songcore_rs_song_loader_free(loader); }
    };
}

// The song loader, as a Zenject service. It only owns the Rust loader that has all
// the state, see rust/songcore/src/songs, and runs it for as long as the game's App
// container lives. Rust declares the same class, to inject it into its hooks, so
// keep the field the same as in rust/songcore/src/songs/loader.rs.
//
// The functions are for C++ that injects this, and use the C ABI. The events are in
// shared/songcore.hpp.
DECLARE_CLASS_CODEGEN_INTERFACES(SongCore::SongLoader, RuntimeSongLoader, System::Object, Zenject::IInitializable*, System::IDisposable*) {
    DECLARE_CTOR(ctor, Zenject::DiContainer* container);
    DECLARE_SIMPLE_DTOR();
    DECLARE_OVERRIDE_METHOD_MATCH(void, Initialize, &Zenject::IInitializable::Initialize);
    DECLARE_OVERRIDE_METHOD_MATCH(void, Dispose, &System::IDisposable::Dispose);

    public:
        /// @brief loads the new songs, or all of them again
        songcore::Completion RefreshSongs(bool fullRefresh = false) { return songcore::refresh_songs(fullRefresh); }

        /// @brief gives the game the level packs again, in the next frame
        void RefreshLevelPacks() { songcore::refresh_level_packs(); }

        /// @brief deletes the level at this path, and its files
        songcore::Completion DeleteSong(std::string_view levelPath) { return songcore::delete_song(levelPath); }
        songcore::Completion DeleteSong(CustomBeatmapLevel* level) { return level ? DeleteSong(level->customLevelPath) : songcore::Completion(); }

        /// @brief these return nullptr if there is no such level
        CustomBeatmapLevel* GetLevelByPath(std::string_view levelPath) { return Object(songcore::level_by_path(levelPath)); }
        CustomBeatmapLevel* GetLevelByLevelID(std::string_view levelID) { return Object(songcore::level_by_id(levelID)); }
        CustomBeatmapLevel* GetLevelByHash(std::string_view hash) { return Object(songcore::level_by_hash(hash)); }

        /// @brief every loaded level, the WIP ones last
        static std::vector<CustomBeatmapLevel*> GetAllLevels();

        std::string get_SongPath() const { return songcore::preferred_level_path(); }
        __declspec(property(get=get_SongPath)) std::string SongPath;
        std::string get_WIPSongPath() const { return songcore::preferred_wip_level_path(); }
        __declspec(property(get=get_WIPSongPath)) std::string WIPSongPath;

        bool get_AreSongsRefreshing() const { return songcore::are_songs_refreshing(); }
        __declspec(property(get=get_AreSongsRefreshing)) bool AreSongsRefreshing;
        bool get_AreSongsLoaded() const { return songcore::are_songs_loaded(); }
        __declspec(property(get=get_AreSongsLoaded)) bool AreSongsLoaded;
        float get_Progress() const { return songcore::load_progress(); }
        __declspec(property(get=get_Progress)) float Progress;

        /// @brief these are nullptr before the game starts
        GlobalNamespace::BeatmapLevelPack* get_CustomLevelPack() const { return songcore::custom_level_pack(); }
        __declspec(property(get=get_CustomLevelPack)) GlobalNamespace::BeatmapLevelPack* CustomLevelPack;
        GlobalNamespace::BeatmapLevelPack* get_CustomWIPLevelPack() const { return songcore::custom_wip_level_pack(); }
        __declspec(property(get=get_CustomWIPLevelPack)) GlobalNamespace::BeatmapLevelPack* CustomWIPLevelPack;
        GlobalNamespace::BeatmapLevelsRepository* get_CustomBeatmapLevelsRepository() const { return songcore::custom_beatmap_levels_repository(); }
        __declspec(property(get=get_CustomBeatmapLevelsRepository)) GlobalNamespace::BeatmapLevelsRepository* CustomBeatmapLevelsRepository;

    private:
        /// @brief nullptr if Rust could not make it
        std::unique_ptr<songcore_rs_song_loader const, RustSongLoaderDeleter> _loader;

        static CustomBeatmapLevel* Object(std::optional<songcore::Level> const& level) {
            return level ? static_cast<CustomBeatmapLevel*>(level->beatmap_level()) : nullptr;
        }
};

static_assert(sizeof(SongCore::SongLoader::RuntimeSongLoader) == 24);
