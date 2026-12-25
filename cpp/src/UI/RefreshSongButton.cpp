#include "UI/RefreshSongButton.hpp"
#include "songcore.h"
#include "bsml/BSML.hpp"

DEFINE_TYPE(SongCore::UI, RefreshSongButton);

namespace SongCore::UI {
    void RefreshSongButton::ctor() {
        _menuButton = BSML::MenuButton::Make_new("Refresh Songs", "Refresh your loaded songs", [](){
            if (!songcore_are_songs_refreshing()) {
                songcore_completion_free(songcore_refresh_songs(false));
            }
        });
    }

    void RefreshSongButton::Initialize() {
        BSML::Register::RegisterMenuButton(_menuButton);
    }

    void RefreshSongButton::Dispose() {
        BSML::Register::UnRegisterMenuButton(_menuButton);
    }
}
