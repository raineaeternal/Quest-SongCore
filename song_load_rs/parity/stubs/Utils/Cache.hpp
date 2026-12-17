#pragma once
// Always a cache miss, so every call hashes.
#include <filesystem>
#include <optional>
#include <string>

namespace SongCore::Utils {
    struct CachedSongData { std::optional<std::string> sha1; };
    inline std::optional<CachedSongData> GetCachedInfo(std::filesystem::path const&) { return CachedSongData{}; }
    inline void SetCachedInfo(std::filesystem::path const&, CachedSongData const&) {}
}
