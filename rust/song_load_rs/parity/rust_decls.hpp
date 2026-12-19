// The declarations from include/Utils, repeated so parity.cpp can see them a
// second time under the renamed namespace. Include guards prevent re-including.
namespace SongCore::CustomJSONData {
    struct CustomLevelInfoSaveDataV2;
    struct CustomBeatmapLevelSaveDataV4;
}
namespace SongCore::Utils {
    // Ogg, then WAV, as GetLengthForLevel tries them.
    std::optional<float> GetSongLength(std::filesystem::path const& path);
    std::optional<std::string> GetCustomLevelHash(std::filesystem::path const& levelPath, CustomJSONData::CustomLevelInfoSaveDataV2* saveData);
    std::optional<std::string> GetCustomLevelHash(std::filesystem::path const& levelPath, CustomJSONData::CustomBeatmapLevelSaveDataV4* saveData);
}
