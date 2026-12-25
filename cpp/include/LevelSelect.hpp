#pragma once

#include "custom-types/macros.hpp"
#include "beatsaber-hook/callback.hpp"
#include "SongLoader/CustomBeatmapLevel.hpp"
#include "SongLoader/CustomLevelPack.hpp"
#include "SongLoader/RuntimeSongLoader.hpp"
#include "songcore_rs.h"

#include "Zenject/IInitializable.hpp"
#include "System/IDisposable.hpp"
#include "GlobalNamespace/StandardLevelDetailViewController.hpp"

namespace SongCore {
    /// @brief what the watchers in cpp/src/UI receive when a level is selected
    struct LevelWasSelectedEventArgs {
        /// @brief whether this is a custom level. if true, using the custom** in the unions should be valid, if not, you should be using the interfaces
        bool isCustom = false;
        /// @brief whether this is a WIP level
        bool isWIP = false;

        /// @brief what the level and difficulty say about themselves. Null if there is nothing. Valid during the event
        songcore_rs_level_details const* details = nullptr;

        /// @brief the selected levelpack, may or may not be a custom pack, can be null in favorites & search views!
        union {
            SongCore::SongLoader::CustomLevelPack* customLevelPack = nullptr;
            GlobalNamespace::BeatmapLevelPack* levelPack;
        };

        /// @brief selected beatmap level
        union {
            SongCore::SongLoader::CustomBeatmapLevel* customBeatmapLevel = nullptr;
            GlobalNamespace::BeatmapLevel* beatmapLevel;
        };

        /// @brief selected beatmap key
        GlobalNamespace::BeatmapKey beatmapKey;
    };
}

// The watcher of the detail view. Rust runs the public level selected event;
// this class only exists to subscribe to the view's Unity events with
// custom-types delegates, and to feed the watchers in cpp/src/UI.
// See rust/songcore/src/level_select.rs.
DECLARE_CLASS_CODEGEN_INTERFACES(SongCore, LevelSelect, System::Object, Zenject::IInitializable*, System::IDisposable*) {
        DECLARE_CTOR(ctor, GlobalNamespace::StandardLevelDetailViewController* levelDetailViewController, SongLoader::RuntimeSongLoader* runtimeSongLoader);

        DECLARE_INSTANCE_FIELD_PRIVATE(SongLoader::RuntimeSongLoader*, _runtimeSongLoader);
        DECLARE_INSTANCE_FIELD_PRIVATE(GlobalNamespace::StandardLevelDetailViewController*, _levelDetailViewController);

        DECLARE_OVERRIDE_METHOD_MATCH(void, Initialize, &Zenject::IInitializable::Initialize);
        DECLARE_OVERRIDE_METHOD_MATCH(void, Dispose, &System::IDisposable::Dispose);

        using ChangeDifficultyBeatmapAction = System::Action_1<UnityW<GlobalNamespace::StandardLevelDetailViewController>>;
        using ChangeContentAction = System::Action_2<UnityW<GlobalNamespace::StandardLevelDetailViewController>, GlobalNamespace::StandardLevelDetailViewController::ContentType>;
        DECLARE_INSTANCE_FIELD_PRIVATE(ChangeDifficultyBeatmapAction*, _changeDifficultyBeatmapAction);
        DECLARE_INSTANCE_FIELD_PRIVATE(ChangeContentAction*, _changeContentAction);

    public:
        unordered_event_callback<LevelWasSelectedEventArgs const&> LevelWasSelected;

        GlobalNamespace::BeatmapLevelPack* GetSelectedLevelPack();
        __declspec(property(get=GetSelectedLevelPack)) GlobalNamespace::BeatmapLevelPack* SelectedLevelPack;

        GlobalNamespace::BeatmapLevel* GetSelectedBeatmapLevel();
        __declspec(property(get=GetSelectedBeatmapLevel)) GlobalNamespace::BeatmapLevel* SelectedBeatmapLevel;

        GlobalNamespace::BeatmapKey GetSelectedBeatmapKey();
        __declspec(property(get=GetSelectedBeatmapKey)) GlobalNamespace::BeatmapKey SelectedBeatmapKey;

        GlobalNamespace::BeatmapDifficulty GetSelectedDifficulty();
        __declspec(property(get=GetSelectedDifficulty)) GlobalNamespace::BeatmapDifficulty SelectedDifficulty;

    private:
        void LevelDetailContentChanged(GlobalNamespace::StandardLevelDetailViewController* levelDetailViewController, GlobalNamespace::StandardLevelDetailViewController::ContentType contentType);
        void BeatmapLevelSelected(GlobalNamespace::StandardLevelDetailViewController* levelDetailViewController);

        void StartLevelWasSelectedInvoke();
};
