// The C++ signatures of the reference, calling into Rust. Built with
// -DSongCore=SongCoreRust so both implementations link into one program.
#include "Utils/Hashing.hpp"
#include "Utils/OggVorbis.hpp"
#include "Utils/WavRiff.hpp"
#include "CustomJSONData.hpp"
#include "logging.hpp"
#include "songcore_rs.h"

#include <string>
#include <utility>
#include <vector>

namespace SongCore::Utils {
    static void LogMissingFile(uint8_t const* path, size_t len) {
        ERROR("GetCustomLevelHash File {} did not exist", std::string_view(reinterpret_cast<char const*>(path), len));
    }

    std::optional<std::string> GetCustomLevelHash(std::filesystem::path const& levelPath, SongCore::CustomJSONData::CustomLevelInfoSaveDataV2* saveData) {
        std::vector<std::string> names;
        for (auto val : saveData->difficultyBeatmapSets) {
            if (!val) continue;
            auto difficultyBeatmaps = val->difficultyBeatmaps;
            if (!difficultyBeatmaps) continue;
            for (auto difficultyBeatmap : difficultyBeatmaps) {
                names.emplace_back(static_cast<std::string>(difficultyBeatmap->beatmapFilename));
            }
        }

        std::vector<char const*> pointers;
        for (auto const& name : names) pointers.push_back(name.c_str());

        char hash[41];
        if (!songcore_rs_hash_v2(levelPath.c_str(), pointers.data(), pointers.size(), LogMissingFile, hash)) return std::nullopt;
        return hash;
    }

    std::optional<std::string> GetCustomLevelHash(std::filesystem::path const& levelPath, SongCore::CustomJSONData::CustomBeatmapLevelSaveDataV4* saveData) {
        auto audio = static_cast<std::string>(saveData->audio.audioDataFilename);

        std::vector<std::pair<std::string, std::string>> names;
        for (auto val : saveData->difficultyBeatmaps) {
            if (!val) continue;
            auto lightshowFilename = val->lightshowDataFilename;
            names.emplace_back(
                static_cast<std::string>(val->beatmapDataFilename),
                (!lightshowFilename || lightshowFilename.empty()) ? std::string() : std::string(lightshowFilename));
        }

        std::vector<songcore_rs_difficulty_files> files;
        for (auto const& [beatmap, lightshow] : names) files.push_back({beatmap.c_str(), lightshow.c_str()});

        char hash[41];
        if (!songcore_rs_hash_v4(levelPath.c_str(), audio.c_str(), files.data(), files.size(), LogMissingFile, hash)) return std::nullopt;
        return hash;
    }

    std::expected<float, ScanError> GetLengthFromOggVorbis(std::filesystem::path path) {
        float seconds;
        auto status = songcore_rs_ogg_length(path.c_str(), &seconds);
        if (status != 0) return std::unexpected(static_cast<ScanError>(status - 1));
        return seconds;
    }

    float GetLengthFromWavRiff(std::filesystem::path const& path) {
        auto length = songcore_rs_wav_length(path.c_str());
        if (length == -1.0f) WARNING("Could not parse wav header from {}", path.string());
        return length;
    }
}
