#pragma once

#include <future>
#include <string>
#include <string_view>
#include <filesystem>
#include <vector>
#include <mutex>
#include <set>

#include "beatsaber-hook/callback.hpp"
#include "custom-types/macros.hpp"

#include "LevelLoader.hpp"
#include "CustomLevelPack.hpp"
#include "CustomBeatmapLevel.hpp"
#include "CustomBeatmapLevelsRepository.hpp"

#include "System/Collections/Concurrent/ConcurrentDictionary_2.hpp"
#include "System/Collections/Generic/List_1.hpp"

#include "GlobalNamespace/StandardLevelInfoSaveData.hpp"
#include "GlobalNamespace/EnvironmentInfoSO.hpp"
#include "GlobalNamespace/BeatmapDataLoader.hpp"
#include "GlobalNamespace/CustomLevelLoader.hpp"
#include "GlobalNamespace/BeatmapLevelsModel.hpp"

#include "Zenject/IInitializable.hpp"
#include "Zenject/IInitializable.hpp"
#include "System/IDisposable.hpp"

namespace SongCore::SongLoader {
    namespace Internal {
        using SongDict = ::System::Collections::Concurrent::ConcurrentDictionary_2<StringW, CustomBeatmapLevel*>;
    }

    using SongDict [[deprecated("SongCore no longer keeps its levels in one. Use the C ABI, songcore_all_levels, instead")]] = Internal::SongDict;

    struct RuntimeSongLoaderBridge;
}

DECLARE_CLASS_CODEGEN_INTERFACES(SongCore::SongLoader, RuntimeSongLoader, System::Object, Zenject::IInitializable*, System::IDisposable*) {
    DECLARE_CTOR(ctor, GlobalNamespace::CustomLevelLoader* customLevelLoader, GlobalNamespace::BeatmapLevelsModel* _beatmapLevelsModel, LevelLoader* levelLoader);

    DECLARE_OVERRIDE_METHOD_MATCH(void, Initialize, &Zenject::IInitializable::Initialize);
    DECLARE_OVERRIDE_METHOD_MATCH(void, Dispose, &System::IDisposable::Dispose);

    DECLARE_INSTANCE_FIELD_PRIVATE(GlobalNamespace::CustomLevelLoader*, _customLevelLoader);
    DECLARE_INSTANCE_FIELD_PRIVATE(GlobalNamespace::BeatmapLevelsModel*, _beatmapLevelsModel);
    DECLARE_INSTANCE_FIELD_PRIVATE(LevelLoader*, _levelLoader);

    DECLARE_INSTANCE_FIELD_PRIVATE(SongCore::SongLoader::CustomLevelPack*, _customLevelPack);
    DECLARE_INSTANCE_FIELD_PRIVATE(SongCore::SongLoader::CustomLevelPack*, _customWIPLevelPack);
    DECLARE_INSTANCE_FIELD_PRIVATE(SongCore::SongLoader::CustomBeatmapLevelsRepository*, _customBeatmapLevelsRepository);

    // Copies of the levels Rust has, for the deprecated getters.
    DECLARE_INSTANCE_FIELD_PRIVATE(Internal::SongDict*, _customLevels);
    DECLARE_INSTANCE_FIELD_PRIVATE(Internal::SongDict*, _customWIPLevels);

    public:
        static inline const std::string CUSTOM_LEVEL_PREFIX_ID = "custom_level_";
        static inline const std::string CUSTOM_LEVEL_PACK_PREFIX_ID = "custom_levelPack_";

        /// @brief refreshes the loaded songs, loading any new ones
        /// @param fullRefresh whether to reload every song or only new ones
        /// @return shared future which you may await for when the songs are finished refreshing. if you want an onFinished use the `LevelsLoaded` event
        std::shared_future<void> RefreshSongs(bool fullRefresh = false);

        /// @brief reloads only the levels in one folder, and forgets those that are gone from it
        /// @param path a level's folder, or a folder of them, that is in one of the level paths
        std::shared_future<void> UpdateLevels(std::filesystem::path const& path);

        /// @brief refreshes the level packs in the beatmaplevelsmodel
        void RefreshLevelPacks();

        /// @brief delete a level by providing its level path
        std::future<void> DeleteSong(std::filesystem::path const& levelPath);

        /// @brief delete a level by providing a preview beatmap level, which is used to get the level path
        std::future<void> DeleteSong(SongCore::SongLoader::CustomBeatmapLevel* beatmapLevel);

        /// @brief Returns the instance of the songloader for people not using zenject. only valid when the app context is valid (soft restarts & game start have times when its not valid)
        static RuntimeSongLoader* get_instance() { return _instance; };

        /// @brief Returns the preferred song path.
        std::filesystem::path get_SongPath() const;
        __declspec(property(get = get_SongPath)) std::filesystem::path SongPath;

        /// @brief Returns the current WIP song path.
        std::filesystem::path get_WIPSongPath() const;
        __declspec(property(get = get_WIPSongPath)) std::filesystem::path WIPSongPath;

        /// @brief Returns the custom level dictionary
        [[deprecated("A copy, and changing it does nothing. Use the C ABI, songcore_all_levels, instead")]]
        Internal::SongDict* get_customLevels() const { return _customLevels; };
        __declspec(property(get = get_customLevels)) SongLoader::Internal::SongDict* CustomLevels;

        /// @brief Returns the custom wip level dictionary
        [[deprecated("A copy, and changing it does nothing. Use the C ABI, songcore_all_levels, instead")]]
        Internal::SongDict* get_customWIPLevels() const { return _customWIPLevels; };
        __declspec(property(get = get_customWIPLevels)) SongLoader::Internal::SongDict* CustomWIPLevels;

        /// @brief returns the levelpack songcore makes
        CustomLevelPack* get_CustomLevelPack() const { return _customLevelPack; }
        __declspec(property(get = get_CustomLevelPack)) CustomLevelPack* CustomLevelPack;

        /// @brief returns the wip levelpack songcore makes
        SongCore::SongLoader::CustomLevelPack* get_CustomWIPLevelPack() const { return _customWIPLevelPack; }
        __declspec(property(get = get_CustomWIPLevelPack)) SongCore::SongLoader::CustomLevelPack* CustomWIPLevelPack;

        /// @brief returns the beatmaplevelsrepository songcore makes
        CustomBeatmapLevelsRepository* get_CustomBeatmapLevelsRepository() const { return _customBeatmapLevelsRepository; }
        __declspec(property(get=get_CustomBeatmapLevelsRepository)) CustomBeatmapLevelsRepository* CustomBeatmapLevelsRepository;

        /// @brief lets you check whether songs are currently being refreshed
        bool get_AreSongsRefreshing() {
            using namespace std::chrono_literals;
            std::shared_lock<std::shared_mutex> lock(_currentRefreshMutex);
            // if not valid, we are not refreshing
            if (!_currentlyLoadingFuture.valid()) return false;
            // if not ready, we are refreshing
            return _currentlyLoadingFuture.wait_for(0ns) != std::future_status::ready;
        }

        __declspec(property(get=get_AreSongsRefreshing)) bool AreSongsRefreshing;

        /// @brief lets you check whether songs loaded are valid right now
        bool get_AreSongsLoaded() const { return _areSongsLoaded; }
        __declspec(property(get=get_AreSongsLoaded)) bool AreSongsLoaded;

        /// @brief gets the current song loading progress
        float get_Progress() const { return (float)_loadedSongs / (float)_totalSongs; }
        __declspec(property(get=get_Progress)) float Progress;

        /// @brief gets the total amount of songs to be loaded, may decrease as songs throw errors during load
        size_t get_TotalSongs() const { return (size_t)_totalSongs; }
        __declspec(property(get=get_TotalSongs)) size_t TotalSongs;

        /// @brief gets the current amount of succesfully loaded songs
        size_t get_LoadedSongs() const { return (size_t)_loadedSongs; }
        __declspec(property(get=get_LoadedSongs)) size_t LoadedSongs;

        /// @brief provides access into a span of all loaded levels
        [[deprecated("A copy that the next refresh frees. Use GetAllLevels instead")]]
        std::span<CustomBeatmapLevel* const> get_AllLevels() const { return _allLoadedLevels; };
        __declspec(property(get=get_AllLevels)) std::span<CustomBeatmapLevel* const> AllLevels;

        /// @brief event invoked when songs will be refreshed
        unordered_event_callback<> SongsWillRefresh;

        /// @brief event invoked after song loading has completed, ran on main thread. the provided span is a readonly reference to all levels
        unordered_event_callback<std::span<CustomBeatmapLevel* const>> SongsLoaded;

        /// @brief event invoked before the beatmaplevelsmodel is updated with the new collections
        unordered_event_callback<SongCore::SongLoader::CustomBeatmapLevelsRepository*> CustomLevelPacksWillRefresh;

        /// @brief event invoked after the beatmaplevelsmodel was updated with the new collection
        unordered_event_callback<SongCore::SongLoader::CustomBeatmapLevelsRepository*> CustomLevelPacksRefreshed;

        /// @brief event invoked before a song is deleted so you can do last minute things you want to do with the deleted level
        unordered_event_callback<CustomBeatmapLevel*> SongWillBeDeleted;

        /// @brief event invoked after a song got deleted, so you may redo certain operations
        unordered_event_callback<> SongDeleted;

        /// @brief gets a level by the levelpath
        /// @return nullptr if level not found
        CustomBeatmapLevel* GetLevelByPath(std::filesystem::path const& levelPath);

        /// @brief gets a level by the levelId
        /// @return nullptr if level not found
        CustomBeatmapLevel* GetLevelByLevelID(std::string_view levelID);

        /// @brief gets a level by the hash
        /// @return nullptr if level not found
        CustomBeatmapLevel* GetLevelByHash(std::string_view hash);

        /// @brief gets a level by a search function
        /// @return nullptr if level not found
        CustomBeatmapLevel* GetLevelByFunction(std::function<bool(CustomBeatmapLevel*)> searchFunction);

        /// @brief every loaded level, the non-WIP ones first, as the C ABI hands them
        static std::vector<SongCore::SongLoader::CustomBeatmapLevel*> GetAllLevels();

        /// @brief gets the environment info with environmentName, or default if not found
        /// @param environmentName the name to look for
        /// @param allDirections if the env was not found, use the default for alldirections or not
        /// @return environmentinfo
        GlobalNamespace::EnvironmentInfoSO* GetEnvironmentInfo(StringW environmentName, bool allDirections);

        /// @brief gets all the environment infos with environmentNames
        /// @param environmentsNames the names to look for
        /// @return environmentinfo array
        ArrayW<GlobalNamespace::EnvironmentInfoSO*> GetEnvironmentInfos(std::span<StringW const> environmentsNames);

        /// @brief helper method to get the hash from the level id
        /// @return string view to the hash, or the entire levelid if not a custom level
        static std::string_view GetHashFromLevelID(std::string_view levelid);

        /// @brief helper method to get the hash from the level id
        /// @return string view to the hash, or the entire levelid if not a custom level
        static std::u16string_view GetHashFromLevelID(std::u16string_view levelid);
    private:
        // Rust finds, loads and deletes the levels, see rust/songcore/src/songs.
        // The functions above read these fields inline, in mods that are already built,
        // so the fields up to _allLoadedLevels must keep their order and types.
        friend struct RuntimeSongLoaderBridge;

        /// @param path the only folder to refresh, or null to search all of them
        std::shared_future<void> CreateRefresh(bool fullRefresh, char const* path);

        /// @brief constructs the color schemes from the savedata
        /// @param colorSchemeDatas the save data color schemes
        /// @return constructed color schemes
        ArrayW<GlobalNamespace::ColorScheme*> GetColorSchemes(std::span<GlobalNamespace::BeatmapLevelColorSchemeSaveData* const> colorSchemeDatas);

        /// @brief mutex for accesing the current refresh
        std::shared_mutex _currentRefreshMutex;
        /// @brief the newest refresh that was requested
        std::shared_future<void> _currentlyLoadingFuture;

        // Unused, they only keep the fields after them in place.
        std::shared_mutex _doubleRefreshMutex;
        std::shared_future<void> _doubleRefreshRequestedFuture;
        bool _doubleRefreshIsFull;

        /// @brief how many songs have already been loaded
        std::atomic<size_t> _loadedSongs;
        /// @brief how many songs there are
        std::atomic<size_t> _totalSongs;
        /// @brief are songs done loading
        std::atomic<bool> _areSongsLoaded;
        /// @brief copy of all loaded levels
        std::vector<CustomBeatmapLevel*> _allLoadedLevels;
        static RuntimeSongLoader* _instance;
};
