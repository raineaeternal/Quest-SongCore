#include "SongLoader/NavigationControllerUpdater.hpp"
#include "songcore_rs.h"

DEFINE_TYPE(SongCore::SongLoader, NavigationControllerUpdater);

namespace SongCore::SongLoader {
    void NavigationControllerUpdater::ctor(GlobalNamespace::BeatmapLevelsModel* beatmapLevelsModel, GlobalNamespace::LevelFilteringNavigationController* levelFilteringNavigationController, GlobalNamespace::LevelCollectionViewController* levelCollectionViewController, RuntimeSongLoader* runtimeSongLoader) {
        INVOKE_CTOR();
        _beatmapLevelsModel = beatmapLevelsModel;
        _levelFilteringNavigationController = levelFilteringNavigationController;
        _levelCollectionViewController = levelCollectionViewController;
        _runtimeSongLoader = runtimeSongLoader;
    }

    void NavigationControllerUpdater::Initialize() {
        songcore_rs_song_list_initialize(this);
    }

    void NavigationControllerUpdater::Dispose() {
        songcore_rs_song_list_dispose(this);
    }
}
