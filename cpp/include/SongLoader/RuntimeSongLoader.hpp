#pragma once

#include "custom-types/macros.hpp"
#include "System/IDisposable.hpp"
#include "System/Object.hpp"
#include "Zenject/DiContainer.hpp"
#include "Zenject/IInitializable.hpp"

#include "songcore_rs.h"

#include <memory>

namespace SongCore::SongLoader {
    struct RustSongLoaderDeleter {
        void operator()(songcore_rs_song_loader const* loader) const { songcore_rs_song_loader_free(loader); }
    };
}

// The song loader, as a Zenject service. It only owns the Rust loader that has all
// the state, see rust/songcore/src/songs, and runs it for as long as the game's App
// container lives. Rust declares the same class, to inject it into its hooks, so
// keep the field the same as in rust/songcore/src/songs/loader.rs.
//
// C++ that injects this passes it to the functions in songcore_rs.h, and uses the C ABI
// in shared for the rest.
DECLARE_CLASS_CODEGEN_INTERFACES(SongCore::SongLoader, RuntimeSongLoader, System::Object, Zenject::IInitializable*, System::IDisposable*) {
    DECLARE_CTOR(ctor, Zenject::DiContainer* container);
    DECLARE_SIMPLE_DTOR();
    DECLARE_OVERRIDE_METHOD_MATCH(void, Initialize, &Zenject::IInitializable::Initialize);
    DECLARE_OVERRIDE_METHOD_MATCH(void, Dispose, &System::IDisposable::Dispose);

    private:
        /// @brief nullptr if Rust could not make it
        std::unique_ptr<songcore_rs_song_loader const, RustSongLoaderDeleter> _loader;
};

static_assert(sizeof(SongCore::SongLoader::RuntimeSongLoader) == 24);
