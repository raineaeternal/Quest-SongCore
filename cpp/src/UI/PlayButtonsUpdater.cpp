#include "UI/PlayButtonsUpdater.hpp"
#include "LevelSelect.hpp"
#include "Utils/Guard.hpp"
#include "songcore.h"
#include "logging.hpp"
#include "hooking.hpp"

#include "bsml/Helpers/delegates.hpp"
#include <string_view>

DEFINE_TYPE(SongCore::UI, PlayButtonsUpdater);

bool IsPracticeButtonInteractable = true;
bool IsPlayButtonInteractable = true;

namespace SongCore::UI {
    void PlayButtonsUpdater::ctor(GlobalNamespace::StandardLevelDetailViewController* levelDetailViewController, LevelSelect* levelSelect) {
        _levelDetailViewController = levelDetailViewController;
        _levelSelect = levelSelect;
    }

    void PlayButtonsUpdater::Initialize() {
        _playButton = _levelDetailViewController->_standardLevelDetailView->actionButton;
        _practiceButton = _levelDetailViewController->_standardLevelDetailView->practiceButton;

        _isRefreshing = songcore_are_songs_refreshing();

        // Rust runs these, so nothing may be thrown out of them.
        _refreshStartedSubscription = songcore_on_refresh_started([](void* self) {
            Guard("Updating the play buttons", [&] { static_cast<PlayButtonsUpdater*>(self)->SetIsRefreshing(true); });
        }, this);
        _refreshEndedSubscription = songcore_on_refresh_ended([](void* self, songcore_result) {
            Guard("Updating the play buttons", [&] { static_cast<PlayButtonsUpdater*>(self)->SetIsRefreshing(false); });
        }, this);
        _disablingModsSubscription = songcore_rs_on_play_button_disabling_mods_changed(&PlayButtonsUpdater::DisablingModsSink, this);
        _levelSelect->LevelWasSelected += {&PlayButtonsUpdater::LevelWasSelected, this};

        songcore_rs_play_button_disabling_mods(&PlayButtonsUpdater::DisablingModsSink, this);
    }

    void PlayButtonsUpdater::Dispose() {
        songcore_off_refresh_started(_refreshStartedSubscription);
        songcore_off_refresh_ended(_refreshEndedSubscription);
        songcore_rs_off_play_button_disabling_mods_changed(_disablingModsSubscription);
        _levelSelect->LevelWasSelected -= {&PlayButtonsUpdater::LevelWasSelected, this};

        IsPracticeButtonInteractable = true;
        IsPlayButtonInteractable = true;
    }

    bool PlayButtonsUpdater::IsPlayerAllowedToStart() {
        if (_isRefreshing) return false;
        if (_anyDisablingModInfos) return false;
        if (!_levelIsCustom) return true;
        if (_missingRequirements) return false;

        return true;
    }

    void PlayButtonsUpdater::UpdatePlayButtonsState() {
        auto interactable = IsPlayerAllowedToStart();

        IsPracticeButtonInteractable = interactable;
        IsPlayButtonInteractable = interactable && !_levelIsWIP;

        // if we allow player to start at all, practice button is enabled
        _practiceButton->set_interactable(IsPracticeButtonInteractable);
        // we want it to be "allow to start" and "not wip"
        _playButton->set_interactable(IsPlayButtonInteractable);
    }

    void PlayButtonsUpdater::SetIsRefreshing(bool isRefreshing) {
        _isRefreshing = isRefreshing;
        UpdatePlayButtonsState();
    }

    void PlayButtonsUpdater::LevelWasSelected(LevelWasSelectedEventArgs const& eventArgs) {
        _levelIsCustom = eventArgs.isCustom;
        _levelIsWIP = eventArgs.isWIP;

        _missingRequirements = false;
        if (eventArgs.details) {
            for (auto& requirement : eventArgs.details->requirements) {
                if (!songcore_rs_capability_is_registered(requirement.data, requirement.len)) {
                    _missingRequirements = true;
                    break;
                }
            }
            // A mapper can also mark a single difficulty as WIP.
            for (auto& warning : eventArgs.details->warnings) {
                if (std::string_view(warning) == "WIP") _levelIsWIP = true;
            }
        }

        UpdatePlayButtonsState();
    }

    void PlayButtonsUpdater::DisablingModsSink(void* context, songcore_rs_disabling_mod const* mods, size_t count) {
        static_cast<PlayButtonsUpdater*>(context)->HandleDisablingModsChanged({mods, count});
    }

    void PlayButtonsUpdater::HandleDisablingModsChanged(std::span<songcore_rs_disabling_mod const> disablingMods) {
        _anyDisablingModInfos = !disablingMods.empty();

        UpdatePlayButtonsState();
    }
}

// since the game decided to update button interactability more often, we also have to hook things
// TODO: port to Rust. Blocked: it re-applies the interactability of the PlayButtonsUpdater Zenject
// service, a C++ custom type driven by the Rust song events and play
// button state (rust/songcore/src/registry.rs). The service and its events stay C++ while custom
// types and UI do (docs/rust-interop.md).
MAKE_AUTO_HOOK_MATCH(
    StandardLevelDetailView_ShowContent,
    &GlobalNamespace::StandardLevelDetailView::ShowContent,
    void,
    GlobalNamespace::StandardLevelDetailView* self,
    GlobalNamespace::StandardLevelDetailViewController::ContentType contentType,
    float_t progress
) {
    StandardLevelDetailView_ShowContent(self, contentType, progress);

    if (contentType == GlobalNamespace::StandardLevelDetailViewController::ContentType::OwnedAndReady) {
        self->practiceButton->set_interactable(IsPracticeButtonInteractable);
        self->actionButton->set_interactable(IsPlayButtonInteractable);
    }
}
