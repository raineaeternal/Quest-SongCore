#include "Utils/Hashing.hpp"
#ifdef SONGCORE_RUST
#include "songcore_rs.h"
#else
#include "Utils/Sha1Neon.hpp"
#endif
#include "CustomJSONData.hpp"
#include "Utils/Cache.hpp"
#include "logging.hpp"
#include <filesystem>

using namespace GlobalNamespace;

namespace SongCore::Utils {
#ifdef SONGCORE_RUST
    static void LogMissingFile(uint8_t const* path, size_t len) {
        ERROR("GetCustomLevelHash File {} did not exist", std::string_view(reinterpret_cast<char const*>(path), len));
    }
#endif

    std::optional<std::string> GetCustomLevelHash(std::filesystem::path const& levelPath, SongCore::CustomJSONData::CustomLevelInfoSaveDataV2* saveData) {
        auto start = std::chrono::high_resolution_clock::now();

        // get cached info
        auto cacheData = GetCachedInfo(levelPath);
        if(!cacheData.has_value()) return std::nullopt;

        if (cacheData->sha1.has_value()) {
            DEBUG("GetCustomLevelHash Stop Result {} from cache", *cacheData->sha1);
            return *cacheData->sha1;
        }

#ifdef SONGCORE_RUST
        std::vector<std::string> names;
        for(auto val : saveData->difficultyBeatmapSets) {
            if (!val) continue;
            auto difficultyBeatmaps = val->difficultyBeatmaps;
            if (!difficultyBeatmaps) continue;
            for(auto difficultyBeatmap : difficultyBeatmaps) {
                names.emplace_back(static_cast<std::string>(difficultyBeatmap->beatmapFilename));
            }
        }

        std::vector<char const*> pointers;
        for (auto const& name : names) pointers.push_back(name.c_str());

        char hash[41];
        if (!songcore_rs_hash_v2(levelPath.c_str(), pointers.data(), pointers.size(), LogMissingFile, hash)) return std::nullopt;
        cacheData->sha1 = hash;
#else
        auto infoPath = levelPath / "info.dat";
        if(!std::filesystem::is_regular_file(infoPath)) {
            infoPath = levelPath / "Info.dat";
            if(!std::filesystem::is_regular_file(infoPath)) return std::nullopt;
        }

        auto sha1Neon = SHA1_NEON();
        sha1Neon.updateFile(infoPath);

        for(auto val : saveData->difficultyBeatmapSets) {
            if (!val) continue;
            auto difficultyBeatmaps = val->difficultyBeatmaps;
            if (!difficultyBeatmaps) continue;
            for(auto difficultyBeatmap : difficultyBeatmaps) {
                auto diffPath = levelPath / static_cast<std::string>(difficultyBeatmap->beatmapFilename);
                if(!std::filesystem::is_regular_file(diffPath)) {
                    ERROR("GetCustomLevelHash File {} did not exist", diffPath.string());
                    continue;
                }
                sha1Neon.updateFile(diffPath);
            }
        }

        cacheData->sha1 = sha1Neon.finalize();
#endif
        SetCachedInfo(levelPath, *cacheData);

        std::chrono::milliseconds duration = duration_cast<std::chrono::milliseconds>(std::chrono::high_resolution_clock::now() - start);
        DEBUG("GetCustomLevelHash Stop Result {} Time {}", *cacheData->sha1, duration.count());
        return cacheData->sha1;
    }

    std::optional<std::string> GetCustomLevelHash(std::filesystem::path const& levelPath, SongCore::CustomJSONData::CustomBeatmapLevelSaveDataV4* saveData) {
        auto start = std::chrono::high_resolution_clock::now();

        // get cached info
        auto cacheData = GetCachedInfo(levelPath);
        if(!cacheData.has_value()) return std::nullopt;

        if (cacheData->sha1.has_value()) {
            DEBUG("GetCustomLevelHash Stop Result {} from cache", *cacheData->sha1);
            return *cacheData->sha1;
        }

#ifdef SONGCORE_RUST
        auto audio = static_cast<std::string>(saveData->audio.audioDataFilename);

        std::vector<std::pair<std::string, std::string>> names;
        for(auto val : saveData->difficultyBeatmaps) {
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
        cacheData->sha1 = hash;
#else
        auto infoPath = levelPath / "info.dat";
        if(!std::filesystem::is_regular_file(infoPath)) {
            infoPath = levelPath / "Info.dat";
            if(!std::filesystem::is_regular_file(infoPath)) return std::nullopt;
        }

        auto audioPath = levelPath / static_cast<std::string>(saveData->audio.audioDataFilename);
        if(!std::filesystem::is_regular_file(audioPath)) {
            return std::nullopt;
        }

        auto sha1Neon = SHA1_NEON();
        sha1Neon.updateFile(infoPath);
        sha1Neon.updateFile(audioPath);

        for(auto val : saveData->difficultyBeatmaps) {
            if (!val) continue;
            
            auto diffPath = levelPath / static_cast<std::string>(val->beatmapDataFilename);
            if(!std::filesystem::is_regular_file(diffPath)) {
                ERROR("GetCustomLevelHash File {} did not exist", diffPath.string());
                continue;
            }
            sha1Neon.updateFile(diffPath);

            auto lightshowFilename = val->lightshowDataFilename;
            if (!lightshowFilename || lightshowFilename.empty()) continue;

            auto lightPath = levelPath / std::string(lightshowFilename);
            if (!std::filesystem::is_regular_file(lightPath)) {
                ERROR("GetCustomLevelHash Lighting File {} did not exist", lightPath.string());
                continue;
            }
            sha1Neon.updateFile(lightPath);
        }

        cacheData->sha1 = sha1Neon.finalize();
#endif
        SetCachedInfo(levelPath, *cacheData);

        std::chrono::milliseconds duration = duration_cast<std::chrono::milliseconds>(std::chrono::high_resolution_clock::now() - start);
        DEBUG("GetCustomLevelHash Stop Result {} Time {}", *cacheData->sha1, duration.count());
        return cacheData->sha1;
    }

    std::optional<int> GetDirectoryHash(std::filesystem::path const& directoryPath) {
        if (!std::filesystem::is_directory(directoryPath)) return std::nullopt;

        int hash = 0;
        bool hasFile = false;
        std::error_code error_code;
        auto dir_iter = std::filesystem::directory_iterator(directoryPath, error_code);

        if (error_code) {
            WARNING("Failed to get directory iterator for directory {}: {}", directoryPath.string(), error_code.message());
            return std::nullopt;
        }

        for (auto const& entry : dir_iter) {
            if(!entry.is_directory()) {
                hasFile = true;
                hash ^= entry.file_size() ^ std::chrono::duration_cast<std::chrono::seconds>(std::filesystem::last_write_time(entry).time_since_epoch()).count();
            }
        }

        if(!hasFile)
            return std::nullopt;
        return hash;
    }
}
