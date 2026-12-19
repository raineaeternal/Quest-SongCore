#include "config.hpp"
#include "songcore_rs.h"

Config config;

void LoadConfig() {
    songcore_rs_config_get([](void*, songcore_rs_config const* values) {
        config.customSongNoteColors = values->custom_song_note_colors;
        config.customSongObstacleColors = values->custom_song_obstacle_colors;
        config.customSongEnvironmentColors = values->custom_song_environment_colors;
        config.disableOneSaberOverride = values->disable_one_saber_override;
        config.dontShowSongloaderWarningAgain = values->dont_show_songloader_warning_again;
        config.RootCustomLevelPaths.assign(values->level_paths, values->level_paths + values->level_path_count);
        config.RootCustomWIPLevelPaths.assign(values->wip_level_paths, values->wip_level_paths + values->wip_level_path_count);
    }, nullptr);
}

void SaveConfig() {
    std::vector<char const*> levelPaths;
    for (auto& path : config.RootCustomLevelPaths) levelPaths.push_back(path.c_str());
    std::vector<char const*> wipLevelPaths;
    for (auto& path : config.RootCustomWIPLevelPaths) wipLevelPaths.push_back(path.c_str());

    songcore_rs_config values {
        .custom_song_note_colors = config.customSongNoteColors,
        .custom_song_obstacle_colors = config.customSongObstacleColors,
        .custom_song_environment_colors = config.customSongEnvironmentColors,
        .disable_one_saber_override = config.disableOneSaberOverride,
        .dont_show_songloader_warning_again = config.dontShowSongloaderWarningAgain,
        .level_paths = levelPaths.data(),
        .level_path_count = levelPaths.size(),
        .wip_level_paths = wipLevelPaths.data(),
        .wip_level_path_count = wipLevelPaths.size(),
    };
    songcore_rs_config_set(&values);
}
