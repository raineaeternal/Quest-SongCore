#include "SongLoader/RuntimeSongLoader.hpp"

DEFINE_TYPE(SongCore::SongLoader, RuntimeSongLoader);

namespace SongCore::SongLoader {
    void RuntimeSongLoader::ctor(Zenject::DiContainer* container) {
        INVOKE_CTOR();
        _loader.reset(songcore_rs_song_loader_new(container));
    }

    void RuntimeSongLoader::Initialize() {
        if (_loader) songcore_rs_song_loader_start(_loader.get());
    }

    // The loader itself stays until this is collected, because hooks may still use it.
    void RuntimeSongLoader::Dispose() {
        if (_loader) songcore_rs_song_loader_stop(_loader.get());
    }

    std::vector<CustomBeatmapLevel*> RuntimeSongLoader::GetAllLevels() {
        std::vector<CustomBeatmapLevel*> all;
        songcore::all_levels([&](std::span<songcore_level const* const> levels) {
            for (auto level : levels) all.push_back(reinterpret_cast<CustomBeatmapLevel*>(songcore_level_beatmap_level(level)));
        });
        return all;
    }
}
