#include "SongLoader/NavigationControllerUpdater.hpp"

#include "GlobalNamespace/LevelCollectionTableView.hpp"
#include "GlobalNamespace/AnnotatedBeatmapLevelCollectionsViewController.hpp"
#include "SongLoader/CustomBeatmapLevelsRepository.hpp"
#include "System/Collections/Generic/IReadOnlyList_1.hpp"
#include "System/Action_1.hpp"
#include "UnityEngine/GameObject.hpp"
#include "HMUI/TableView.hpp"
#include "HMUI/ScrollView.hpp"
#include "Utils/Guard.hpp"
#include "songcore.h"
#include "logging.hpp"

#include "bsml/BSML/MainThreadScheduler.hpp"

DEFINE_TYPE(SongCore::SongLoader, NavigationControllerUpdater);

namespace SongCore::SongLoader {
    void NavigationControllerUpdater::ctor(GlobalNamespace::BeatmapLevelsModel* beatmapLevelsModel, GlobalNamespace::LevelFilteringNavigationController* levelFilteringNavigationController, GlobalNamespace::LevelCollectionNavigationController* levelCollectionNavigationController, GlobalNamespace::LevelCollectionViewController* levelCollectionViewController) {
        _levelFilteringNavigationController = levelFilteringNavigationController;
        _levelCollectionNavigationController = levelCollectionNavigationController;
        _levelCollectionViewController = levelCollectionViewController;
        _beatmapLevelsModel = beatmapLevelsModel;
    }

    void NavigationControllerUpdater::Initialize() {
        // Rust runs these, so nothing may be thrown out of them.
        _songsWillRefreshSubscription = songcore_on_songs_will_refresh([](void* self) {
            Guard("Updating the level list", [&] { static_cast<NavigationControllerUpdater*>(self)->SongsWillRefresh(); });
        }, this);
        _songsLoadedSubscription = songcore_on_songs_loaded([](void* self, songcore_level const* const*, size_t) {
            Guard("Updating the level list", [&] { static_cast<NavigationControllerUpdater*>(self)->SongsLoaded(); });
        }, this);
        if (songcore_are_songs_loaded()) {
            SongsLoaded();
        }
    }

    void NavigationControllerUpdater::Dispose() {
        songcore_off_songs_will_refresh(_songsWillRefreshSubscription);
        songcore_off_songs_loaded(_songsLoadedSubscription);
    }

    void NavigationControllerUpdater::SongsWillRefresh() {
        // UpdateCustomSongs combines these packs, which are unset until the first level selection.
        if (!_levelFilteringNavigationController->_ostBeatmapLevelPacks ||
            !_levelFilteringNavigationController->_musicPacksBeatmapLevelPacks) return;

        _levelFilteringNavigationController->_customLevelPacks = nullptr;
        _levelFilteringNavigationController->_annotatedBeatmapLevelCollectionsViewController->ShowLoading();
        _levelCollectionNavigationController->ShowLoading();

        _levelFilteringNavigationController->UpdateCustomSongs();
    }

    void NavigationControllerUpdater::SongsLoaded() {
        auto levelCollectionTableView = _levelCollectionViewController->_levelCollectionTableView;
        auto level = levelCollectionTableView ? levelCollectionTableView->_selectedBeatmapLevel : nullptr;
        auto levelId = level ? level->levelID : "";

        auto tableView = levelCollectionTableView ? levelCollectionTableView->_tableView : nullptr;
        auto scrollView = tableView ? tableView->_scrollView : nullptr;
        float scrollPosition = scrollView ? scrollView->position : 0;

        auto selectedCategory = _levelFilteringNavigationController->selectedLevelCategory;
        if (selectedCategory == GlobalNamespace::SelectLevelCategoryViewController::LevelCategory::MusicPacks
            || selectedCategory == GlobalNamespace::SelectLevelCategoryViewController::LevelCategory::CustomSongs) {
            auto pack = _levelFilteringNavigationController->selectedBeatmapLevelPack;
            if (pack) {
                // check whether the pack was still in the beatmap levels model
                // TODO: Implement properly?
                auto ignoreCase = false;
                if (_beatmapLevelsModel->GetLevelPack(pack->packID, ignoreCase)) {
                    _levelFilteringNavigationController->_levelPackIdToBeSelectedAfterPresent = pack->packID;
                }
                // don't scroll back to the last position if the same pack won't be reselected
                else scrollPosition = 0;
            }
        }

        // thanks metalit for pointing out updatecustomsongs still starts an async thing, doing things this way lets us await the reload to be complete
        BSML::MainThreadScheduler::ScheduleUntil(
            [nav = this->_levelFilteringNavigationController](){
                return nav->_cancellationTokenSource == nullptr;
            },
            [this, levelId, scrollPosition](){
                INFO("Selecting level '{}'", levelId);
                // TODO: Better implement
                auto ignoreCase = false;
                auto level = _beatmapLevelsModel->GetBeatmapLevel(levelId, ignoreCase);

                auto levelCollectionTableView = _levelCollectionViewController->_levelCollectionTableView;
                if (level && levelCollectionTableView) levelCollectionTableView->SelectLevel(level);

                auto tableView = levelCollectionTableView ? levelCollectionTableView->_tableView : nullptr;
                auto scrollView = tableView ? tableView->_scrollView : nullptr;

                if (scrollView) scrollView->ScrollTo(scrollPosition, false);
            }
        );
    }
}
