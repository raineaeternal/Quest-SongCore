// The C++ hooks that stay C++, see rust/songcore/src/hooks for the Rust ones
// and docs/rust-interop.md for why. Only the repository hooks below need C++
// custom types; the song audio ones are marked with what blocks their port.

#include "hooking.hpp"
#include "logging.hpp"
#include "tasks.hpp"

#include "SongLoader/CustomBeatmapLevelsRepository.hpp"
#include "SongLoader/RuntimeSongLoader.hpp"

#include "BGLib/DotnetExtension/Collections/LRUCache_2.hpp"
#include "GlobalNamespace/BeatmapLevelsModel.hpp"
#include "GlobalNamespace/BeatmapLevelLoader.hpp"
#include "GlobalNamespace/BeatmapLevelDataLoader.hpp"
#include "GlobalNamespace/GameplayCoreSceneSetupData.hpp"
#include "GlobalNamespace/ReferenceCountingCache_2.hpp"
#include "GlobalNamespace/FileSystemBeatmapLevelData.hpp"
#include "GlobalNamespace/AudioClipAsyncLoaderExtensions.hpp"

#include "System/Threading/Tasks/Task_1.hpp"
#include "System/Threading/Tasks/Task.hpp"
#include "UnityEngine/AudioClip.hpp"

#include <string>
#include <thread>
#include <unordered_map>

using namespace GlobalNamespace;
using namespace System::Threading;
using namespace System::Threading::Tasks;
using namespace System::Collections::Generic;

namespace {
// TODO: port the two SongAudio hooks below and the table erasure in
// HandleItemWillBeRemovedFromCache to Rust together. Blocked: this table is
// shared state the hooks read, and state Rust hooks read has to live in Rust,
// so it moves first. Also, the MoveNext hook targets the compiler-generated
// coroutine class GameplayCoreSceneSetupData__LoadAndTransformBeatmapDataAsync_d__32,
// which bs_cordl emits no bindings for, so that one hook would have to look
// its class up by name.
using SongAudioTask = Task_1<UnityW<UnityEngine::AudioClip>>;
// Entries are erased with the level LRU. The LRU/cache owns the managed objects;
// this table records identity only and never extends their lifetime.
// A loader-cache hit may belong only to a menu request. Track this level's own
// acquisition so revisits reuse its reference and level eviction releases it once.
std::unordered_map<IBeatmapLevelData*, SongAudioTask*> levelAudioRequests;
thread_local GameplayCoreSceneSetupData* gameplayAudioContext = nullptr;
struct GameplayAudioScope {
    GameplayCoreSceneSetupData* previous;
    explicit GameplayAudioScope(GameplayCoreSceneSetupData* current) : previous(gameplayAudioContext) { gameplayAudioContext = current; }
    ~GameplayAudioScope() { gameplayAudioContext = previous; }
};
}

// Let LoadSong identify the gameplay setup during this async resume.
// Restore the previous context when MoveNext returns.
MAKE_AUTO_ORIG_HOOK_MATCH(SongAudio_GameplayLoadMoveNext, &GameplayCoreSceneSetupData__LoadAndTransformBeatmapDataAsync_d__32::MoveNext,
    void, GameplayCoreSceneSetupData__LoadAndTransformBeatmapDataAsync_d__32* self) {
    GameplayAudioScope scope(self->__4__this);
    SongAudio_GameplayLoadMoveNext(self);
}

MAKE_AUTO_ORIG_HOOK_MATCH(SongAudio_LoadSong, &AudioClipAsyncLoaderExtensions::LoadSong,
    SongAudioTask*, AudioClipAsyncLoader* loader, IBeatmapLevelData* data) {
    auto context = gameplayAudioContext;

    auto level = context ? context->beatmapLevel : nullptr;
    auto levelId = level ? level->levelID : StringW(nullptr);

    auto model = context ? context->_beatmapLevelsModel : nullptr;
    auto levelLoader = model ? i2c::try_cast<BeatmapLevelLoader*>(reinterpret_cast<System::Object*>(model->levelLoader)) : nullptr;
    auto levelCache = levelLoader ? levelLoader->_loadedBeatmapLevelDataCache : nullptr;

    // Do we have cached gameplay data for this level? If so, we can skip the normal async load and return the cached task.
    IBeatmapLevelData* cachedData = nullptr;
    bool cachedGameplay = context && loader == context->_audioClipAsyncLoader && data == context->get_beatmapLevelData()
        && levelId && levelId.starts_with(u"custom_level_") && levelCache
        && levelCache->TryGetFromCache(levelId, by_ref(cachedData)) && cachedData == data;
    if (!cachedGameplay) return SongAudio_LoadSong(loader, data);
    // The state machine performs one song acquisition per resume. Nested/menu
    // work after that acquisition must keep the original reference-count behavior.
    gameplayAudioContext = nullptr;

    // Check if the level data is a FileSystemBeatmapLevelData, which is the type used for custom levels.
    // If it is, we can use the songAudioClipPath to get the cache key and check if we have a cached audio task for this level data.
    auto fileData = i2c::try_cast<FileSystemBeatmapLevelData*>(reinterpret_cast<System::Object*>(data));
    if (!fileData) return SongAudio_LoadSong(loader, data);
    auto key = loader->GetCacheKey(fileData->songAudioClipPath);
    auto cache = reinterpret_cast<ReferenceCountingCache_2<int32_t, SongAudioTask*>*>(loader->_cache);

    // Find existing task for this level data in the levelAudioRequests map.
    // If we have a cached task and it's still valid, return it. Otherwise, load the song and store the new task in the map.
    SongAudioTask* task = nullptr;
    auto owned = levelAudioRequests.find(data);
    if (owned != levelAudioRequests.end() && cache->TryGet(key, by_ref(task))
        && task == owned->second && cache->GetReferenceCount(key) > 0) {
        return task;
    }
    // We don't have a valid cached task, so we need to load the song and store the new task in the map.
    task = SongAudio_LoadSong(loader, data);
    if (task) levelAudioRequests[data] = task;
    return task;
}

// we return our own levels repository to which we can add packs we please
// TODO: port to Rust. Blocked: it builds the C++ custom type CustomBeatmapLevelsRepository.
// Rust creates no custom types (docs/rust-interop.md), so this stays C++ for good.
MAKE_AUTO_ORIG_HOOK_MATCH(BeatmapLevelsModel_CreateAllLoadedBeatmapLevelPacks, &BeatmapLevelsModel::LoadAllBeatmapLevelPacks, void, BeatmapLevelsModel* self) {
    BeatmapLevelsModel_CreateAllLoadedBeatmapLevelPacks(self);

    auto custom = SongCore::SongLoader::CustomBeatmapLevelsRepository::New_ctor();
    auto levelPacks = self->____allLoadedBeatmapLevelsRepository->____beatmapLevelPacks;
    auto packCount = levelPacks.size();
    for (int i = 0; i < packCount; i++) {
        custom->AddLevelPack(levelPacks[i]);
    }

    custom->FixBackingDictionaries();

    self->_allLoadedBeatmapLevelsRepository = custom;
}

// hook to ensure a beatmaps data is actually fully unloaded
// TODO: port to Rust with the SongAudio hooks above: it only trims their shared table.
MAKE_AUTO_HOOK_MATCH(BeatmapLevelLoader_HandleItemWillBeRemovedFromCache, &BeatmapLevelLoader::HandleItemWillBeRemovedFromCache, void, BeatmapLevelLoader* self, StringW beatmapLevelId, IBeatmapLevelData* beatmapLevel) {
    DEBUG("BeatmapLevelLoader_HandleItemWillBeRemovedFromCache");
    // Track the item being removed from the cache so we can remove it from our own cache as well
    levelAudioRequests.erase(beatmapLevel);
    BeatmapLevelLoader_HandleItemWillBeRemovedFromCache(self, beatmapLevelId, beatmapLevel);

    if (beatmapLevelId.starts_with(u"custom_level_"))
        self->_beatmapLevelDataLoader->TryUnload(beatmapLevelId);
}

// TODO: port to Rust. Blocked: it returns the C++ custom type CustomBeatmapLevelsRepository,
// which RuntimeSongLoader owns, and waits on the refresh; in Rust that wait would need a managed
// TaskCompletionSource resolved from a spawned thread instead of C++ StartTask.
MAKE_AUTO_ORIG_HOOK_MATCH(BeatmapLevelsModel_ReloadCustomLevelPackCollectionAsync, &BeatmapLevelsModel::ReloadCustomLevelPackCollectionAsync, Task_1<GlobalNamespace::BeatmapLevelsRepository*>*, BeatmapLevelsModel* self, CancellationToken cancellationToken) {
    // the loader answers for itself, fields the game already reads inline
    auto loader = SongCore::SongLoader::RuntimeSongLoader::get_instance();
    if (loader && loader->AreSongsLoaded && !loader->AreSongsRefreshing) {
        return Task_1<GlobalNamespace::BeatmapLevelsRepository*>::FromResult(static_cast<GlobalNamespace::BeatmapLevelsRepository*>(loader->CustomBeatmapLevelsRepository));
    }

    // no loader yet, or levels weren't loaded or we are refreshing right now, so make the user wait
    return SongCore::StartTask<GlobalNamespace::BeatmapLevelsRepository*>([](SongCore::CancellationToken cancelToken) -> GlobalNamespace::BeatmapLevelsRepository* {
        using namespace std::chrono_literals;
        auto loader = SongCore::SongLoader::RuntimeSongLoader::get_instance();
        while (loader && loader->AreSongsRefreshing && !cancelToken.IsCancellationRequested) std::this_thread::sleep_for(100ms);
        return loader ? loader->CustomBeatmapLevelsRepository : nullptr;
    }, std::forward<SongCore::CancellationToken>(cancellationToken));
}
