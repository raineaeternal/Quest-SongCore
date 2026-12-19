#pragma once
// Stand-ins for the game types Hashing.cpp reads, so it compiles on a PC.
#include <chrono>
#include <filesystem>
#include <optional>
#include <string>
#include <utility>
#include <vector>

struct StringW {
    std::optional<std::string> value;
    explicit operator std::string() const { return value.value_or(""); }
    explicit operator bool() const { return value.has_value(); }
    bool empty() const { return !value || value->empty(); }
};

template <class T>
struct ArrayW : std::vector<T> {
    explicit operator bool() const { return true; }
};

namespace GlobalNamespace {}

namespace SongCore::CustomJSONData {
    struct CustomLevelInfoSaveDataV2 {
        struct Beatmap { StringW beatmapFilename; };
        struct Set { ArrayW<Beatmap*> difficultyBeatmaps; };
        ArrayW<Set*> difficultyBeatmapSets;
    };

    struct CustomBeatmapLevelSaveDataV4 {
        struct Audio { StringW audioDataFilename; };
        struct Beatmap { StringW beatmapDataFilename; StringW lightshowDataFilename; };
        Audio audio;
        ArrayW<Beatmap*> difficultyBeatmaps;
    };
}
