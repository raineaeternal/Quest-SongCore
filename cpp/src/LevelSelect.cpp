// The watcher of the detail view; the public event it feeds is Rust's, see
// rust/songcore/src/level_select.rs.

#include "LevelSelect.hpp"
#include "logging.hpp"
#include "songcore_rs.h"

#include "SongLoader/CustomBeatmapLevel.hpp"
#include "Utils/Guard.hpp"

#include "bsml/Helpers/delegates.hpp"

#include <string>

DEFINE_TYPE(SongCore, LevelSelect);

namespace SongCore {
    void LevelSelect::ctor(GlobalNamespace::StandardLevelDetailViewController* levelDetailViewController, SongLoader::RuntimeSongLoader* runtimeSongLoader) {
        INVOKE_CTOR();
        _levelDetailViewController = levelDetailViewController;
        _runtimeSongLoader = runtimeSongLoader;
    }

    void LevelSelect::Initialize() {
        _changeDifficultyBeatmapAction = BSML::MakeSystemAction<UnityW<GlobalNamespace::StandardLevelDetailViewController>>(
            std::function<void(UnityW<GlobalNamespace::StandardLevelDetailViewController>)>(
                std::bind(&LevelSelect::BeatmapLevelSelected, this, std::placeholders::_1)
            )
        );

        _levelDetailViewController->add_didChangeDifficultyBeatmapEvent(_changeDifficultyBeatmapAction);

        _changeContentAction = custom_types::MakeDelegate<System::Action_2<UnityW<GlobalNamespace::StandardLevelDetailViewController>, GlobalNamespace::StandardLevelDetailViewController::ContentType>*>(
            std::function<void(UnityW<GlobalNamespace::StandardLevelDetailViewController>, GlobalNamespace::StandardLevelDetailViewController::ContentType)>(
                std::bind(&LevelSelect::LevelDetailContentChanged, this, std::placeholders::_1, std::placeholders::_2)
            )
        );

        _levelDetailViewController->add_didChangeContentEvent(_changeContentAction);
    }

    void LevelSelect::Dispose() {
        _levelDetailViewController->remove_didChangeDifficultyBeatmapEvent(_changeDifficultyBeatmapAction);
        _levelDetailViewController->remove_didChangeContentEvent(_changeContentAction);
    }

    void LevelSelect::LevelDetailContentChanged(GlobalNamespace::StandardLevelDetailViewController* levelDetailViewController, GlobalNamespace::StandardLevelDetailViewController::ContentType contentType) {
        if (contentType == GlobalNamespace::StandardLevelDetailViewController::ContentType::OwnedAndReady) {
            StartLevelWasSelectedInvoke();
        }
    }

    void LevelSelect::BeatmapLevelSelected(GlobalNamespace::StandardLevelDetailViewController* levelDetailViewController) {
        StartLevelWasSelectedInvoke();
    }

    void LevelSelect::StartLevelWasSelectedInvoke() {
        LevelWasSelectedEventArgs eventArgs;

        eventArgs.levelPack = GetSelectedLevelPack();
        eventArgs.beatmapLevel = GetSelectedBeatmapLevel();
        eventArgs.beatmapKey = GetSelectedBeatmapKey();
        eventArgs.isCustom = false;

        // if no beatmap level selected, return
        if (!eventArgs.beatmapLevel) return;

        auto key = reinterpret_cast<songcore_rs_beatmap_key const*>(&eventArgs.beatmapKey);
        eventArgs.isCustom = static_cast<bool>(i2c::try_cast<SongLoader::CustomBeatmapLevel*>(eventArgs.beatmapLevel));
        if (eventArgs.isCustom) {
            eventArgs.isWIP = static_cast<std::string>(eventArgs.beatmapKey.levelId).ends_with(" WIP");
            auto invoke = [&](songcore_rs_level_details const* details) {
                eventArgs.details = details;
                Guard("Showing the selected level", [&] { LevelWasSelected.invoke(eventArgs); });
            };
            songcore_rs_level_details_of(_runtimeSongLoader, key, [](void* context, songcore_rs_level_details const* details) {
                (*static_cast<decltype(invoke)*>(context))(details);
            }, &invoke);
        } else {
            LevelWasSelected.invoke(eventArgs);
        }

        // The public event; Rust works out the custom level's parts itself.
        songcore_rs_level_selected(_runtimeSongLoader, eventArgs.levelPack, eventArgs.beatmapLevel, key);
    }

    GlobalNamespace::BeatmapLevelPack* LevelSelect::GetSelectedLevelPack() {
        return _levelDetailViewController->_pack;
    }

    GlobalNamespace::BeatmapLevel* LevelSelect::GetSelectedBeatmapLevel() {
        return _levelDetailViewController->beatmapLevel;
    }

    GlobalNamespace::BeatmapKey LevelSelect::GetSelectedBeatmapKey() {
        return _levelDetailViewController->beatmapKey;
    }

    GlobalNamespace::BeatmapDifficulty LevelSelect::GetSelectedDifficulty() {
        return _levelDetailViewController->beatmapKey.difficulty;
    }
}
