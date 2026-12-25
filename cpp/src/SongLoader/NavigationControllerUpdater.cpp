#include "SongLoader/NavigationControllerUpdater.hpp"

#include "GlobalNamespace/LevelCollectionTableView.hpp"
#include "GlobalNamespace/AnnotatedBeatmapLevelCollectionsViewController.hpp"
#include "SongLoader/CustomBeatmapLevelsRepository.hpp"
#include "GlobalNamespace/LevelSearchViewController.hpp"
#include "System/Collections/Generic/IReadOnlyCollection_1.hpp"
#include "System/Collections/Generic/IReadOnlyList_1.hpp"
#include "System/Threading/CancellationTokenSource.hpp"
#include "System/Action_1.hpp"
#include "UnityEngine/GameObject.hpp"
#include "HMUI/TableView.hpp"
#include "HMUI/ScrollView.hpp"
#include "logging.hpp"

#include "bsml/BSML/MainThreadScheduler.hpp"

#include <chrono>
#include <memory>
#include <string_view>
#include <unordered_map>

DEFINE_TYPE(SongCore::SongLoader, NavigationControllerUpdater);

namespace SongCore::SongLoader {
    namespace {
        using Clock = std::chrono::steady_clock;
        using LevelList = System::Collections::Generic::IReadOnlyList_1<GlobalNamespace::BeatmapLevel*>;

        // How long to wait for the list after everything that fills it is done.
        constexpr auto LIST_TIMEOUT = std::chrono::seconds(2);

        int Count(LevelList* levels) {
            return levels ? levels->i___System__Collections__Generic__IReadOnlyCollection_1_T_()->get_Count() : 0;
        }

        /// @brief what to select in `after`: the level that was selected in `before`, or else the next one there that still exists, or else the previous one
        GlobalNamespace::BeatmapLevel* ReadLevelToSelect(LevelList* before, GlobalNamespace::BeatmapLevel* selected, LevelList* after) {
            if (!selected) return nullptr;

            // The views are into the levels' own strings, which `after` keeps alive.
            std::unordered_map<std::u16string_view, GlobalNamespace::BeatmapLevel*> remaining;
            for (int i = 0, count = Count(after); i < count; i++) {
                auto level = after->get_Item(i);
                if (level && level->levelID) remaining.try_emplace(static_cast<std::u16string_view>(level->levelID), level);
            }
            auto find = [&](GlobalNamespace::BeatmapLevel* level) -> GlobalNamespace::BeatmapLevel* {
                if (!level || !level->levelID) return nullptr;
                auto itr = remaining.find(static_cast<std::u16string_view>(level->levelID));
                return itr == remaining.end() ? nullptr : itr->second;
            };
            if (auto level = find(selected)) return level;

            // By ID, because a full refresh makes new objects.
            auto isSelected = [&](GlobalNamespace::BeatmapLevel* level) { return level && level->levelID == selected->levelID; };
            int count = Count(before);
            int index = 0;
            while (index < count && !isSelected(before->get_Item(index))) index++;
            if (index == count) return nullptr;
            for (int i = index + 1; i < count; i++) {
                if (auto level = find(before->get_Item(i))) return level;
            }
            for (int i = index - 1; i >= 0; i--) {
                if (auto level = find(before->get_Item(i))) return level;
            }
            return nullptr;
        }
    }

    void NavigationControllerUpdater::ctor(GlobalNamespace::BeatmapLevelsModel* beatmapLevelsModel, RuntimeSongLoader* runtimeSongLoader, GlobalNamespace::LevelFilteringNavigationController* levelFilteringNavigationController, GlobalNamespace::LevelCollectionNavigationController* levelCollectionNavigationController, GlobalNamespace::LevelCollectionViewController* levelCollectionViewController) {
        _runtimeSongLoader = runtimeSongLoader;
        _levelFilteringNavigationController = levelFilteringNavigationController;
        _levelCollectionNavigationController = levelCollectionNavigationController;
        _levelCollectionViewController = levelCollectionViewController;
        _beatmapLevelsModel = beatmapLevelsModel;
    }

    void NavigationControllerUpdater::Initialize() {
        _runtimeSongLoader->SongsWillRefresh += {&NavigationControllerUpdater::SongsWillRefresh, this};
        _runtimeSongLoader->SongsLoaded += {&NavigationControllerUpdater::SongsLoaded, this};
        if (_runtimeSongLoader->AreSongsLoaded) {
            SongsLoaded(RuntimeSongLoader::GetAllLevels());
        }
    }

    void NavigationControllerUpdater::Dispose() {
        _runtimeSongLoader->SongsWillRefresh -= {&NavigationControllerUpdater::SongsWillRefresh, this};
        _runtimeSongLoader->SongsLoaded -= {&NavigationControllerUpdater::SongsLoaded, this};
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

    void NavigationControllerUpdater::SongsLoaded(std::span<SongLoader::CustomBeatmapLevel* const> levels) {
        auto levelCollectionTableView = _levelCollectionViewController->_levelCollectionTableView;
        // The list still shows the levels from before the refresh.
        _previousLevels = levelCollectionTableView ? levelCollectionTableView->_beatmapLevels : nullptr;
        _previousSelection = levelCollectionTableView ? levelCollectionTableView->_selectedBeatmapLevel : nullptr;

        auto tableView = levelCollectionTableView ? levelCollectionTableView->_tableView : nullptr;
        auto scrollView = tableView ? tableView->_scrollView : nullptr;
        // Empty if the list will not show the same pack.
        std::optional<float> scrollPosition;
        if (scrollView) scrollPosition = scrollView->position;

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
                else scrollPosition.reset();
            }
        }

        // thanks metalit for pointing out updatecustomsongs still starts an async thing, doing things this way lets us await the reload to be complete
        // The search fills the list even later, in an async thing of its own.
        auto idleSince = std::make_shared<std::optional<Clock::time_point>>();
        BSML::MainThreadScheduler::ScheduleUntil(
            [this, idleSince](){
                auto search = _levelFilteringNavigationController->_levelSearchViewController;
                if (_levelFilteringNavigationController->_cancellationTokenSource || (search && search->_cancellationTokenSource)) {
                    idleSince->reset();
                    return false;
                }
                if (IsListReplaced()) return true;
                // The list may not be reloaded at all, for example when it is not showing.
                if (!idleSince->has_value()) *idleSince = Clock::now();
                return Clock::now() - idleSince->value() > LIST_TIMEOUT;
            },
            [this, scrollPosition](){
                if (IsListReplaced()) UpdateSelection(scrollPosition);
                _previousLevels = nullptr;
                _previousSelection = nullptr;
            }
        );
    }

    bool NavigationControllerUpdater::IsListReplaced() {
        auto table = _levelCollectionViewController->_levelCollectionTableView;
        return table && table->_beatmapLevels && table->_beatmapLevels != _previousLevels;
    }

    void NavigationControllerUpdater::UpdateSelection(std::optional<float> scrollPosition) {
        auto table = _levelCollectionViewController->_levelCollectionTableView;
        if (auto level = ReadLevelToSelect(_previousLevels, _previousSelection, table->_beatmapLevels)) {
            INFO("Selecting level '{}'", level->levelID);
            table->SelectLevel(level);
        }

        auto tableView = table->_tableView;
        auto scrollView = tableView ? tableView->_scrollView : nullptr;
        if (scrollView && scrollPosition) scrollView->ScrollTo(*scrollPosition, false);
    }
}
