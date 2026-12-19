#pragma once

#include <filesystem>
#include <vector>

/// @brief C++'s copy of the settings. Rust owns the file and the defaults, see rust/songcore_qmod/src/config.rs
struct Config {
    /// @brief whether to apply note colors from diffs
    bool customSongNoteColors;
    /// @brief whether to apply obstacle colors from diffs
    bool customSongObstacleColors;
    /// @brief whether to apply environment colors from diffs
    bool customSongEnvironmentColors;

    /// @brief whether the saber count override should be ignored
    bool disableOneSaberOverride;

    /// @brief whether to not show the songloader warning again
    bool dontShowSongloaderWarningAgain;

    /// @brief multiple paths to folders to load songs from, in case user has multiple folders. Not exposed
    std::vector<std::filesystem::path> RootCustomLevelPaths;

    /// @brief multiple paths to folders to load WIP songs from, in case user has multiple folders. Not exposed
    std::vector<std::filesystem::path> RootCustomWIPLevelPaths;
};

extern Config config;

/// @brief passes the copy to Rust, which saves it
void SaveConfig();
/// @brief fills the copy from Rust
void LoadConfig();
