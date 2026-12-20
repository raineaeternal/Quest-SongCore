#pragma once

#include "CustomJSONData.hpp"
#include "custom-types/macros.hpp"
#include "System/Object.hpp"
#include "Zenject/IInitializable.hpp"
#include "System/IDisposable.hpp"
#include "UnityEngine/UI/Button.hpp"

#include "songcore_rs.h"
#include "SongLoader/RuntimeSongLoader.hpp"
#include "LevelSelect.hpp"
#include "CustomJSONData.hpp"

#include "GlobalNamespace/StandardLevelDetailViewController.hpp"
#include "GlobalNamespace/StandardLevelDetailView.hpp"
#include "GlobalNamespace/LevelSelectionNavigationController.hpp"
#include "SongLoader/CustomBeatmapLevel.hpp"

DECLARE_CLASS_CODEGEN_INTERFACES(SongCore::UI, PlayButtonsUpdater, System::Object, Zenject::IInitializable*, System::IDisposable*) {
    DECLARE_CTOR(ctor, SongLoader::RuntimeSongLoader* runtimeSongLoader, GlobalNamespace::StandardLevelDetailViewController* levelDetailViewController, LevelSelect* levelSelect);
    DECLARE_INSTANCE_FIELD_PRIVATE(SongLoader::RuntimeSongLoader*, _runtimeSongLoader);
    DECLARE_INSTANCE_FIELD_PRIVATE(GlobalNamespace::StandardLevelDetailViewController*, _levelDetailViewController);
    DECLARE_INSTANCE_FIELD_PRIVATE(LevelSelect*, _levelSelect);

    DECLARE_INSTANCE_FIELD_PRIVATE(UnityEngine::UI::Button*, _playButton);
    DECLARE_INSTANCE_FIELD_PRIVATE(UnityEngine::UI::Button*, _practiceButton);

    DECLARE_OVERRIDE_METHOD_MATCH(void, Initialize, &Zenject::IInitializable::Initialize);
    DECLARE_OVERRIDE_METHOD_MATCH(void, Dispose, &System::IDisposable::Dispose);

    private:
        void SongsWillRefresh();
        void SongsLoaded(std::span<SongLoader::CustomBeatmapLevel* const> levels);
        void LevelWasSelected(LevelWasSelectedEventArgs const& eventArgs);

        bool IsPlayerAllowedToStart();
        void UpdatePlayButtonsState();

        /// @brief whether there are any disabling mod infos
        bool _anyDisablingModInfos;
        bool _isRefreshing;
        bool _levelIsCustom;
        bool _levelIsWIP;
        bool _missingRequirements;
        std::uint64_t _disablingModsSubscription;
        void HandleDisablingModsChanged(std::span<songcore_rs_disabling_mod const> disablingMods);
        static void DisablingModsSink(void* context, songcore_rs_disabling_mod const* mods, size_t count);
};