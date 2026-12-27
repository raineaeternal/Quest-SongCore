#include "UI/ColorsOptions.hpp"
#include "songcore_rs.h"
#include "assets.hpp"
#include "logging.hpp"

#include "UnityEngine/Resources.hpp"
#include "bsml/BSML.hpp"
#include "bsml/Helpers/delegates.hpp"

DEFINE_TYPE(SongCore::UI, ColorsOptions);

namespace SongCore::UI {
    void ColorsOptions::ctor(GlobalNamespace::StandardLevelDetailViewController* levelDetailViewController) {
        INVOKE_CTOR();
        _levelDetailViewController = levelDetailViewController;
        _modalHideAction = BSML::MakeSystemAction<>(
            [this](){
                if(onModalHide) onModalHide();
            }
        );
    }

    void ColorsOptions::Show() {
        _colorsOptionsModal->Show();
    }

    void ColorsOptions::Parse() {
        if (!_colorsOptionsModal) {
            BSML::parse_and_construct(IncludedAssets::colors_bsml, _levelDetailViewController->_standardLevelDetailView->transform, this);
            _modalPosition = _colorsOptionsModal->transform->position;
        }
    }

    void ColorsOptions::PostParse() {
        auto colorSchemeViewPrefab = UnityEngine::Resources::FindObjectsOfTypeAll<GlobalNamespace::ColorSchemeView*>().front();
        auto colorSchemeViewObject = UnityEngine::Object::Instantiate(colorSchemeViewPrefab->gameObject, _selectedColorBG);
        _colorSchemeView = colorSchemeViewObject->GetComponent<GlobalNamespace::ColorSchemeView*>();
        _colorsOptionsModal->onHide = std::bind(&ColorsOptions::Dismiss, this);
    }

    void ColorsOptions::Dismiss() {
        _colorsOptionsModal->HMUI::ModalView::Hide(false, _modalHideAction);
    }

    bool ColorsOptions::get_customSongNoteColors() { return songcore_rs_setting_get(SONGCORE_RS_NOTE_COLORS); }
    void ColorsOptions::set_customSongNoteColors(bool value) {
        songcore_rs_setting_set(SONGCORE_RS_NOTE_COLORS, value);
    }

    bool ColorsOptions::get_customSongObstacleColors() { return songcore_rs_setting_get(SONGCORE_RS_OBSTACLE_COLORS); }
    void ColorsOptions::set_customSongObstacleColors(bool value) {
        songcore_rs_setting_set(SONGCORE_RS_OBSTACLE_COLORS, value);
    }

    bool ColorsOptions::get_customSongEnvironmentColors() { return songcore_rs_setting_get(SONGCORE_RS_ENVIRONMENT_COLORS); }
    void ColorsOptions::set_customSongEnvironmentColors(bool value) {
        songcore_rs_setting_set(SONGCORE_RS_ENVIRONMENT_COLORS, value);
    }

    static UnityEngine::Color ToUnity(songcore_rs_color const& color) {
        return {color.r, color.g, color.b, color.a};
    }

    void ColorsOptions::SetColors(songcore_rs_color_preview const& colors) {
        _colorSchemeView->SetColors(
            ToUnity(colors.saber_left),
            ToUnity(colors.saber_right),
            ToUnity(colors.environment_left),
            ToUnity(colors.environment_right),
            ToUnity(colors.environment_left_boost),
            ToUnity(colors.environment_right_boost),
            ToUnity(colors.obstacle)
        );
    }
}
