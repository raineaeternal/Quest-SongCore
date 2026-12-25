#include "SongLoader/NavigationControllerUpdater.hpp"

#include "GlobalNamespace/LevelCollectionTableView.hpp"
#include "GlobalNamespace/AnnotatedBeatmapLevelCollectionsViewController.hpp"
#include "GlobalNamespace/LevelSearchViewController.hpp"
#include "System/Collections/Generic/IReadOnlyCollection_1.hpp"
#include "System/Collections/Generic/IReadOnlyList_1.hpp"
#include "System/Threading/CancellationTokenSource.hpp"
#include "System/Action_1.hpp"
#include "UnityEngine/GameObject.hpp"
#include "HMUI/TableView.hpp"
#include "HMUI/ScrollView.hpp"
#include "Utils/Guard.hpp"
#include "songcore.h"
#include "logging.hpp"

#include "bsml/BSML/MainThreadScheduler.hpp"

#include <chrono>
#include <memory>
#include <span>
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

        /// @brief what to select in `after`: the level that was selected in `before` or what replaced it, or else the next one there that still exists, or else the previous one
        GlobalNamespace::BeatmapLevel* ReadLevelToSelect(LevelList* before, GlobalNamespace::BeatmapLevel* selected, GlobalNamespace::BeatmapLevel* replacedBy, LevelList* after) {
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
            if (auto level = find(replacedBy)) return level;
            if (auto level = find(selected)) return level;

            // By ID, because a level that is loaded again is a new object.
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

        /// @brief the new version of a level whose files changed, or null
        GlobalNamespace::BeatmapLevel* FindReplacement(GlobalNamespace::BeatmapLevel* level, songcore_library_change const& change) {
            auto object = [](songcore_level const* level) {
                return reinterpret_cast<GlobalNamespace::BeatmapLevel*>(songcore_level_beatmap_level(level));
            };
            if (!level) return nullptr;
            for (auto removed : std::span(change.removed, change.removed_count)) {
                if (object(removed) != level) continue;
                auto now = songcore_library_by_path(change.library, songcore_level_path(removed));
                return now ? object(now) : nullptr;
            }
            return nullptr;
        }
    }

    void NavigationControllerUpdater::ctor(GlobalNamespace::BeatmapLevelsModel* beatmapLevelsModel, GlobalNamespace::LevelFilteringNavigationController* levelFilteringNavigationController, GlobalNamespace::LevelCollectionNavigationController* levelCollectionNavigationController, GlobalNamespace::LevelCollectionViewController* levelCollectionViewController) {
        _levelFilteringNavigationController = levelFilteringNavigationController;
        _levelCollectionNavigationController = levelCollectionNavigationController;
        _levelCollectionViewController = levelCollectionViewController;
        _beatmapLevelsModel = beatmapLevelsModel;
        _changes = 0;
    }

    void NavigationControllerUpdater::Initialize() {
        // Rust runs this, so nothing may be thrown out of it.
        _libraryChangedSubscription = songcore_on_library_changed([](void* self, songcore_library_change const* change) {
            Guard("Updating the level list", [&] { static_cast<NavigationControllerUpdater*>(self)->LibraryChanged(*change); });
        }, this);
    }

    void NavigationControllerUpdater::Dispose() {
        songcore_off_library_changed(_libraryChangedSubscription);
        _changes++;
    }

    void NavigationControllerUpdater::LibraryChanged(songcore_library_change const& change) {
        auto nav = _levelFilteringNavigationController;
        // UpdateCustomSongs combines these packs, which are unset until the first level selection.
        // That asks for the custom packs by itself.
        if (!nav->_ostBeatmapLevelPacks || !nav->_musicPacksBeatmapLevelPacks) return;

        // The list still shows the levels from before the change.
        auto table = _levelCollectionViewController->_levelCollectionTableView;
        _previousLevels = table ? table->_beatmapLevels : nullptr;
        _previousSelection = table ? table->_selectedBeatmapLevel : nullptr;
        _replacedBy = FindReplacement(_previousSelection, change);

        auto tableView = table ? table->_tableView : nullptr;
        auto scrollView = tableView ? tableView->_scrollView : nullptr;
        // Empty if the list will not show the same pack.
        std::optional<float> scrollPosition;
        if (scrollView) scrollPosition = scrollView->position;

        auto selectedCategory = nav->selectedLevelCategory;
        if (selectedCategory == GlobalNamespace::SelectLevelCategoryViewController::LevelCategory::MusicPacks
            || selectedCategory == GlobalNamespace::SelectLevelCategoryViewController::LevelCategory::CustomSongs) {
            auto pack = nav->selectedBeatmapLevelPack;
            if (pack) {
                auto ignoreCase = false;
                if (_beatmapLevelsModel->GetLevelPack(pack->packID, ignoreCase)) {
                    nav->_levelPackIdToBeSelectedAfterPresent = pack->packID;
                }
                // don't scroll back to the last position if the same pack won't be reselected
                else scrollPosition.reset();
            }
        }

        nav->_customLevelPacks = nullptr;
        nav->UpdateCustomSongs();

        // thanks metalit for pointing out updatecustomsongs still starts an async thing, doing things this way lets us await the reload to be complete
        // The search fills the list even later, in an async thing of its own.
        auto id = ++_changes;
        auto idleSince = std::make_shared<std::optional<Clock::time_point>>();
        BSML::MainThreadScheduler::ScheduleUntil(
            [this, id, idleSince](){
                if (id != _changes) return true;
                auto nav = _levelFilteringNavigationController;
                auto search = nav->_levelSearchViewController;
                if (nav->_cancellationTokenSource || (search && search->_cancellationTokenSource)) {
                    idleSince->reset();
                    return false;
                }
                if (IsListReplaced()) return true;
                // The list may not be reloaded at all, for example when it is not showing.
                if (!idleSince->has_value()) *idleSince = Clock::now();
                return Clock::now() - idleSince->value() > LIST_TIMEOUT;
            },
            [this, id, scrollPosition](){
                if (id != _changes) return;
                if (IsListReplaced()) UpdateSelection(scrollPosition);
                _previousLevels = nullptr;
                _previousSelection = nullptr;
                _replacedBy = nullptr;
            }
        );
    }

    bool NavigationControllerUpdater::IsListReplaced() {
        auto table = _levelCollectionViewController->_levelCollectionTableView;
        return table && table->_beatmapLevels && table->_beatmapLevels != _previousLevels;
    }

    void NavigationControllerUpdater::UpdateSelection(std::optional<float> scrollPosition) {
        auto table = _levelCollectionViewController->_levelCollectionTableView;
        if (auto level = ReadLevelToSelect(_previousLevels, _previousSelection, _replacedBy, table->_beatmapLevels)) {
            INFO("Selecting level '{}'", level->levelID);
            table->SelectLevel(level);
        }

        auto tableView = table->_tableView;
        auto scrollView = tableView ? tableView->_scrollView : nullptr;
        if (scrollView && scrollPosition) scrollView->ScrollTo(*scrollPosition, false);
    }
}
