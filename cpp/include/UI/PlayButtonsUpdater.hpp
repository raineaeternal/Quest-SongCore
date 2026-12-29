#pragma once

#include <cstdint>

#include "custom-types/macros.hpp"
#include "System/IDisposable.hpp"
#include "System/Object.hpp"
#include "Zenject/IInitializable.hpp"

#include "GlobalNamespace/StandardLevelDetailViewController.hpp"
#include "LevelSelect.hpp"
#include "SongLoader/RuntimeSongLoader.hpp"

// Disables the play buttons. Rust has the logic and declares the same class, so keep
// the fields the same as in rust/songcore/src/play_buttons.rs.
DECLARE_CLASS_CODEGEN_INTERFACES(SongCore::UI, PlayButtonsUpdater, System::Object, Zenject::IInitializable*, System::IDisposable*) {
    DECLARE_CTOR(ctor, GlobalNamespace::StandardLevelDetailViewController* levelDetailViewController, LevelSelect* levelSelect, SongLoader::RuntimeSongLoader* runtimeSongLoader);
    DECLARE_INSTANCE_FIELD_PRIVATE(GlobalNamespace::StandardLevelDetailViewController*, _levelDetailViewController);
    DECLARE_INSTANCE_FIELD_PRIVATE(LevelSelect*, _levelSelect);
    DECLARE_INSTANCE_FIELD_PRIVATE(SongLoader::RuntimeSongLoader*, _runtimeSongLoader);

    DECLARE_OVERRIDE_METHOD_MATCH(void, Initialize, &Zenject::IInitializable::Initialize);
    DECLARE_OVERRIDE_METHOD_MATCH(void, Dispose, &System::IDisposable::Dispose);

    private:
        void LevelWasSelected(LevelWasSelectedEventArgs const& eventArgs);

        std::uint64_t _refreshStartedSubscription;
        std::uint64_t _refreshEndedSubscription;
        std::uint64_t _disablingModsSubscription;
        bool _isWIP;
        bool _missesRequirements;
};

static_assert(sizeof(SongCore::UI::PlayButtonsUpdater) == 72);
