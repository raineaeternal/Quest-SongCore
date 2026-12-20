// The C++ side of rust/songcore/src/songs.rs, which finds, loads, deletes and
// looks up the levels and runs the public events. This has the Zenject object,
// the level packs, and the copies the game and the C++ getters read.

#include "SongLoader/RuntimeSongLoader.hpp"
#include "SongLoader/CustomBeatmapLevel.hpp"
#include "SongLoader/CustomBeatmapLevelsRepository.hpp"
#include "SongLoader/CustomLevelPack.hpp"
#include "Utils/Guard.hpp"
#include "songcore_bridge.h"
#include "songcore_rs.h"

#include "logging.hpp"
#include "assets.hpp"

#include "bsml/BSML/MainThreadScheduler.hpp"
#include "bsml/Helpers/utilities.hpp"

#include <algorithm>
#include <memory>

DEFINE_TYPE(SongCore::SongLoader, RuntimeSongLoader);

namespace SongCore::SongLoader {
    RuntimeSongLoader* RuntimeSongLoader::_instance = nullptr;

    // Runs the loader's own event on the main thread, and waits for it. The
    // public events are Rust's, which it runs around the bridge calls.
    template <typename... TArgs>
    static void InvokeEvent(unordered_event_callback<TArgs...> const& event, std::type_identity_t<TArgs>... args) {
        // Shared, because the waiting thread may go on before set_value has returned.
        auto ran = std::make_shared<std::promise<void>>();
        auto future = ran->get_future();
        BSML::MainThreadScheduler::Schedule([&, ran] {
            Guard("A song event handler", [&] { event.invoke(args...); });
            ran->set_value();
        });
        future.wait();
    }

    // Rust calls this when the work behind a future is done. `context` is the
    // std::promise<void> that was released to it.
    static void Fulfill(void* context) {
        std::unique_ptr<std::promise<void>>(static_cast<std::promise<void>*>(context))->set_value();
    }

    void RuntimeSongLoader::ctor(GlobalNamespace::CustomLevelLoader* customLevelLoader, GlobalNamespace::BeatmapLevelsModel* beatmapLevelsModel, LevelLoader* levelLoader) {
        INVOKE_CTOR();

        _beatmapLevelsModel = beatmapLevelsModel;
        _customLevelLoader = customLevelLoader;
        _levelLoader = levelLoader;

        auto t = time(nullptr);
        auto localTime = *localtime(&t);
        auto evilTime = (localTime.tm_mday == 1 && localTime.tm_mon == 3);
        bool doEvil = evilTime || ((rand() % 20) == 0);

        _customLevelPack = CustomLevelPack::New(fmt::format("{}CustomLevels", CUSTOM_LEVEL_PACK_PREFIX_ID), "Custom Levels", BSML::Utilities::LoadSpriteRaw(ArrayW<uint8_t>(doEvil ? IncludedAssets::Resources::CustomLevelsCoverEvil_png : IncludedAssets::Resources::CustomLevelsCover_png)));
        _customWIPLevelPack = CustomLevelPack::New(fmt::format("{}CustomWIPLevels", CUSTOM_LEVEL_PACK_PREFIX_ID), "Custom WIP Levels", BSML::Utilities::LoadSpriteRaw(ArrayW<uint8_t>(IncludedAssets::Resources::CustomWIPLevelsCover_png)));
        _customBeatmapLevelsRepository = CustomBeatmapLevelsRepository::New_ctor();

        _customLevels = Internal::SongDict::New_ctor();
        _customWIPLevels = Internal::SongDict::New_ctor();
    }

    void RuntimeSongLoader::Initialize() {
        DEBUG("RuntimeSongLoader Initialize");
        if (_instance) { return; }
        _instance = this;

        RefreshSongs(true);
    }

    void RuntimeSongLoader::Dispose() {
        if (_instance == this) {
            _instance = nullptr;
            songcore_rs_songs_clear();
        }

        _customLevels->Clear();
        _customWIPLevels->Clear();
    }

    std::shared_future<void> RuntimeSongLoader::RefreshSongs(bool fullRefresh) {
        auto loader = _levelLoader->RustLoader();
        auto promise = std::make_unique<std::promise<void>>();
        auto future = promise->get_future().share();

        // The newest request finishes last, so its future tells whether any is running.
        std::unique_lock<std::shared_mutex> lock(_currentRefreshMutex);
        _currentlyLoadingFuture = future;
        songcore_rs_songs_refresh(this, &loader, fullRefresh, Fulfill, promise.release());
        return future;
    }

    std::future<void> RuntimeSongLoader::DeleteSong(std::filesystem::path const& levelPath) {
        auto promise = std::make_unique<std::promise<void>>();
        auto future = promise->get_future();
        songcore_rs_song_delete(this, levelPath.c_str(), Fulfill, promise.release());
        return future;
    }

    std::future<void> RuntimeSongLoader::DeleteSong(CustomBeatmapLevel* beatmapLevel) {
        if (!beatmapLevel) return std::future<void>();
        return DeleteSong(static_cast<std::string>(beatmapLevel->customLevelPath));
    }

    void RuntimeSongLoader::RefreshLevelPacks() {
        auto allLoaded = i2c::cast<SongLoader::CustomBeatmapLevelsRepository*>(_beatmapLevelsModel->_allLoadedBeatmapLevelsRepository);
        for (auto pack : _customBeatmapLevelsRepository->BeatmapLevelPacks) {
            allLoaded->RemoveLevelPack(pack);
        }
        _customBeatmapLevelsRepository->ClearLevelPacks();

        _customBeatmapLevelsRepository->AddLevelPack(_customLevelPack);
        _customBeatmapLevelsRepository->AddLevelPack(_customWIPLevelPack);

        InvokeEvent(CustomLevelPacksWillRefresh, _customBeatmapLevelsRepository);
        songcore_rs_packs_will_refresh(_customBeatmapLevelsRepository);

        _customBeatmapLevelsRepository->FixBackingDictionaries();

        for (auto pack : _customBeatmapLevelsRepository->BeatmapLevelPacks) {
            allLoaded->AddLevelPack(pack);
        }

        allLoaded->FixBackingDictionaries();

        songcore_rs_packs_refreshed(_customBeatmapLevelsRepository);
        InvokeEvent(CustomLevelPacksRefreshed, _customBeatmapLevelsRepository);
    }

    CustomBeatmapLevel* RuntimeSongLoader::GetLevelByPath(std::filesystem::path const& levelPath) {
        return static_cast<CustomBeatmapLevel*>(songcore_rs_song_by_path(levelPath.c_str()));
    }

    CustomBeatmapLevel* RuntimeSongLoader::GetLevelByLevelID(std::string_view levelID) {
        return static_cast<CustomBeatmapLevel*>(songcore_rs_song_by_id(levelID.data(), levelID.size()));
    }

    CustomBeatmapLevel* RuntimeSongLoader::GetLevelByHash(std::string_view hash) {
        return static_cast<CustomBeatmapLevel*>(songcore_rs_song_by_hash(hash.data(), hash.size()));
    }

    namespace {
        struct Search {
            std::function<bool(CustomBeatmapLevel*)>& function;
            CustomBeatmapLevel* found = nullptr;
        };

        void SearchSink(void* context, void* level, bool) {
            auto& search = *static_cast<Search*>(context);
            auto candidate = static_cast<CustomBeatmapLevel*>(level);
            if (!search.found && search.function(candidate)) search.found = candidate;
        }

        void PathSink(void* context, char const* path) {
            *static_cast<std::filesystem::path*>(context) = path;
        }
    }

    CustomBeatmapLevel* RuntimeSongLoader::GetLevelByFunction(std::function<bool(CustomBeatmapLevel*)> searchFunction) {
        Search search{searchFunction};
        songcore_rs_songs_get(SearchSink, &search);
        return search.found;
    }

    std::vector<CustomBeatmapLevel*> RuntimeSongLoader::GetAllLevels() {
        std::vector<CustomBeatmapLevel*> levels;
        songcore_rs_songs_get([](void* context, void* level, bool) {
            static_cast<std::vector<CustomBeatmapLevel*>*>(context)->push_back(static_cast<CustomBeatmapLevel*>(level));
        }, &levels);
        return levels;
    }

    std::filesystem::path RuntimeSongLoader::get_SongPath() const {
        std::filesystem::path path;
        songcore_rs_level_path_preferred(false, PathSink, &path);
        return path;
    }

    std::filesystem::path RuntimeSongLoader::get_WIPSongPath() const {
        std::filesystem::path path;
        songcore_rs_level_path_preferred(true, PathSink, &path);
        return path;
    }

    std::string_view RuntimeSongLoader::GetHashFromLevelID(std::string_view levelid) {
        if (!levelid.starts_with("custom_level_")) return levelid;
        levelid = levelid.substr(13);
        return levelid.substr(0, levelid.find(' '));
    }

    std::u16string_view RuntimeSongLoader::GetHashFromLevelID(std::u16string_view levelid) {
        if (!levelid.starts_with(u"custom_level_")) return levelid;
        levelid = levelid.substr(13);
        return levelid.substr(0, levelid.find(u' '));
    }

    // What Rust calls, with access to the loader's fields.
    struct RuntimeSongLoaderBridge {
        static void WillRefresh(RuntimeSongLoader* self) {
            InvokeEvent(self->SongsWillRefresh);
            self->_areSongsLoaded = false;
            self->_loadedSongs = 0;
        }

        static void Found(RuntimeSongLoader* self, size_t loaded, size_t total) {
            self->_totalSongs = total;
            self->_loadedSongs = loaded;
        }

        static void Loaded(RuntimeSongLoader* self) { self->_loadedSongs++; }

        static void AllLoaded(RuntimeSongLoader* self, std::span<sc_song const> songs) {
            std::vector<CustomBeatmapLevel*> levels, wipLevels;
            self->_customLevels->Clear();
            self->_customWIPLevels->Clear();
            for (auto& song : songs) {
                auto level = static_cast<CustomBeatmapLevel*>(song.level);
                (song.wip ? wipLevels : levels).push_back(level);
                auto copy = song.wip ? self->_customWIPLevels : self->_customLevels;
                copy->TryAdd(StringW(std::string_view(song.path, song.path_length)), level);
            }

            self->_customLevelPack->SetLevels(levels);
            self->_customLevelPack->SortLevels();
            self->_customWIPLevelPack->SetLevels(wipLevels);
            self->_customWIPLevelPack->SortLevels();

            levels.insert(levels.end(), wipLevels.begin(), wipLevels.end());
            self->_allLoadedLevels = std::move(levels);

            self->RefreshLevelPacks();
            InvokeEvent(self->SongsLoaded, self->_allLoadedLevels);
            self->_areSongsLoaded = true;
        }

        static void WillBeDeleted(RuntimeSongLoader* self, sc_song const& song) {
            InvokeEvent(self->SongWillBeDeleted, static_cast<CustomBeatmapLevel*>(song.level));
        }

        // The packs and _allLoadedLevels keep the level until the next refresh.
        static void Deleted(RuntimeSongLoader* self, sc_song const& song) {
            auto copy = song.wip ? self->_customWIPLevels : self->_customLevels;
            copy->System_Collections_Generic_IDictionary_TKey_TValue__Remove(StringW(std::string_view(song.path, song.path_length)));
            InvokeEvent(self->SongDeleted);
        }
    };
}

using SongCore::SongLoader::RuntimeSongLoader;
using SongCore::SongLoader::RuntimeSongLoaderBridge;

extern "C" {
void sc_songs_will_refresh(void* owner) {
    Guard("Starting a refresh", [&] { RuntimeSongLoaderBridge::WillRefresh(static_cast<RuntimeSongLoader*>(owner)); });
}

void sc_songs_found(void* owner, size_t loaded, size_t total) {
    RuntimeSongLoaderBridge::Found(static_cast<RuntimeSongLoader*>(owner), loaded, total);
}

void sc_song_loaded(void* owner) {
    RuntimeSongLoaderBridge::Loaded(static_cast<RuntimeSongLoader*>(owner));
}

void sc_songs_loaded(void* owner, sc_song const* songs, size_t count) {
    Guard("Finishing a refresh", [&] { RuntimeSongLoaderBridge::AllLoaded(static_cast<RuntimeSongLoader*>(owner), {songs, count}); });
}

void sc_song_will_be_deleted(void* owner, sc_song const* song) {
    Guard("Deleting a song", [&] { RuntimeSongLoaderBridge::WillBeDeleted(static_cast<RuntimeSongLoader*>(owner), *song); });
}

void sc_song_deleted(void* owner, sc_song const* song) {
    Guard("Deleting a song", [&] { RuntimeSongLoaderBridge::Deleted(static_cast<RuntimeSongLoader*>(owner), *song); });
}

void sc_refresh_level_packs(void* owner) {
    Guard("Refreshing the level packs", [&] { static_cast<RuntimeSongLoader*>(owner)->RefreshLevelPacks(); });
}

void* sc_custom_level_pack(void* owner) {
    return static_cast<RuntimeSongLoader*>(owner)->get_CustomLevelPack();
}

void* sc_custom_wip_level_pack(void* owner) {
    return static_cast<RuntimeSongLoader*>(owner)->get_CustomWIPLevelPack();
}

void* sc_repository(void* owner) {
    return static_cast<RuntimeSongLoader*>(owner)->get_CustomBeatmapLevelsRepository();
}

bool sc_are_songs_refreshing(void* owner) {
    return static_cast<RuntimeSongLoader*>(owner)->get_AreSongsRefreshing();
}

bool sc_are_songs_loaded(void* owner) {
    return static_cast<RuntimeSongLoader*>(owner)->get_AreSongsLoaded();
}

float sc_load_progress(void* owner) {
    return static_cast<RuntimeSongLoader*>(owner)->get_Progress();
}
}
