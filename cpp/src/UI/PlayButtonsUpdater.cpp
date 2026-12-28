#include "UI/PlayButtonsUpdater.hpp"
#include "songcore_rs.h"

DEFINE_TYPE(SongCore::UI, PlayButtonsUpdater);

namespace SongCore::UI {
    void PlayButtonsUpdater::ctor(GlobalNamespace::StandardLevelDetailViewController* levelDetailViewController, LevelSelect* levelSelect, SongLoader::RuntimeSongLoader* runtimeSongLoader) {
        INVOKE_CTOR();
        _levelDetailViewController = levelDetailViewController;
        _levelSelect = levelSelect;
        _runtimeSongLoader = runtimeSongLoader;
    }

    void PlayButtonsUpdater::Initialize() {
        songcore_rs_play_buttons_initialize(this);
        _levelSelect->LevelWasSelected += {&PlayButtonsUpdater::LevelWasSelected, this};
    }

    void PlayButtonsUpdater::Dispose() {
        _levelSelect->LevelWasSelected -= {&PlayButtonsUpdater::LevelWasSelected, this};
        songcore_rs_play_buttons_dispose(this);
    }

    void PlayButtonsUpdater::LevelWasSelected(LevelWasSelectedEventArgs const& eventArgs) {
        songcore_rs_play_buttons_level_selected(this, reinterpret_cast<songcore_rs_beatmap_key const*>(&eventArgs.beatmapKey));
    }
}
