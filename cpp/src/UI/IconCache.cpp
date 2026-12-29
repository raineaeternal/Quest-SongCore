#include "UI/IconCache.hpp"
#include "assets.hpp"
#include "songcore_rs.h"
#include "bsml/Helpers/utilities.hpp"

DEFINE_TYPE(SongCore::UI, IconCache);

#define GetIconImpl(fieldname, assetname) do { \
        if (!fieldname) fieldname = BSML::Utilities::LoadSpriteRaw(ArrayW<uint8_t>(IncludedAssets::Resources::assetname##_png)); \
        return fieldname; \
} while(0)

#define DestroyIcon(fieldname) do { \
    if (fieldname && fieldname->m_CachedPtr.m_value) \
        UnityEngine::Object::Destroy(fieldname); \
    fieldname = nullptr; \
} while(0)
namespace SongCore::UI {
    void IconCache::ctor(SongLoader::RuntimeSongLoader* runtimeSongLoader) {
        INVOKE_CTOR();
        _runtimeSongLoader = runtimeSongLoader;
        // Rust fills the same dictionary, so this field keeps every sprite that it adds.
        _pathIcons = songcore_rs_path_icons(runtimeSongLoader);
    }

    // Rust destroys those in _pathIcons, when RuntimeSongLoader is disposed.
    void IconCache::Dispose() {
        DestroyIcon(_colorsIcon);
        DestroyIcon(_environmentIcon);
        DestroyIcon(_extraDiffsIcon);
        DestroyIcon(_folderIcon);
        DestroyIcon(_haveReqIcon);
        DestroyIcon(_infoIcon);
        DestroyIcon(_oneSaberIcon);
        DestroyIcon(_missingReqIcon);
        DestroyIcon(_standardIcon);
        DestroyIcon(_warningIcon);
        DestroyIcon(_haveSuggestionIcon);
        DestroyIcon(_missingSuggestionIcon);
        DestroyIcon(_deleteIcon);
    }

    UnityEngine::Sprite* IconCache::GetIconForPath(std::string_view path) {
        return songcore_rs_icon_for_path(_runtimeSongLoader, {path.data(), path.size()});
    }

    UnityEngine::Sprite* IconCache::GetColorsIcon() { GetIconImpl(_colorsIcon, Colors); }
    UnityEngine::Sprite* IconCache::GetEnvironmentIcon() { GetIconImpl(_environmentIcon, Environment); }
    UnityEngine::Sprite* IconCache::GetExtraDiffsIcon() { GetIconImpl(_extraDiffsIcon, ExtraDiffsIcon); }
    UnityEngine::Sprite* IconCache::GetFolderIcon() { GetIconImpl(_folderIcon, FolderIcon); }
    UnityEngine::Sprite* IconCache::GetHaveReqIcon() { GetIconImpl(_haveReqIcon, GreenCheck); }
    UnityEngine::Sprite* IconCache::GetInfoIcon() { GetIconImpl(_infoIcon, Info); }
    UnityEngine::Sprite* IconCache::GetOneSaberIcon() { GetIconImpl(_oneSaberIcon, OneSaber); }
    UnityEngine::Sprite* IconCache::GetMissingReqIcon() { GetIconImpl(_missingReqIcon, RedX); }
    UnityEngine::Sprite* IconCache::GetStandardIcon() { GetIconImpl(_standardIcon, Standard); }
    UnityEngine::Sprite* IconCache::GetWarningIcon() { GetIconImpl(_warningIcon, Warning); }
    UnityEngine::Sprite* IconCache::GetHaveSuggestionIcon() { GetIconImpl(_haveSuggestionIcon, YellowCheck); }
    UnityEngine::Sprite* IconCache::GetMissingSuggestionIcon() { GetIconImpl(_missingSuggestionIcon, YellowX); }
    UnityEngine::Sprite* IconCache::GetDeleteIcon() { GetIconImpl(_deleteIcon, DeleteIcon); }
}
