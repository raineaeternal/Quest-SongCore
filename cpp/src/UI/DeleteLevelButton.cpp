#include "UI/DeleteLevelButton.hpp"
#include "logging.hpp"
#include "assets.hpp"

#include "UnityEngine/UI/Button.hpp"
#include "UnityEngine/Transform.hpp"
#include "GlobalNamespace/StandardLevelDetailView.hpp"
#include "UnityEngine/UI/LayoutElement.hpp"
#include "UnityEngine/UI/ContentSizeFitter.hpp"

#include "bsml/BSML.hpp"
#include "bsml/BSML/Components/ButtonIconImage.hpp"

DEFINE_TYPE(SongCore::UI, DeleteLevelButton);

namespace SongCore::UI {
    void DeleteLevelButton::ctor(GlobalNamespace::StandardLevelDetailViewController* standardLevelDetailViewController, LevelSelect* levelSelect, IconCache* iconCache, ProgressBar* progressBar) {
        INVOKE_CTOR();
        _levelDetailViewController = standardLevelDetailViewController;
        _levelSelect = levelSelect;
        _iconCache = iconCache;
        _progressBar = progressBar;
    }

    void DeleteLevelButton::Initialize() {
        _levelSelect->LevelWasSelected += {&DeleteLevelButton::LevelWasSelected, this};

        auto detailView = _levelDetailViewController->_standardLevelDetailView;
        auto parent = detailView->practiceButton->transform->parent;

        // create button
        BSML::parse_and_construct("<icon-button id='_deleteButton' pref-width='10' pref-height='10' on-click='AttemptDeleteCurrentlySelectedLevel'/>", parent, this);
        _deleteButtonRoot = _deleteButton->gameObject;
        /// make sure it's the leftmost button
        _deleteButtonRoot->transform->SetAsFirstSibling();
        // sprite, scale, skew fixing
        auto buttonImg = _deleteButtonRoot->GetComponent<BSML::ButtonIconImage*>();
        buttonImg->SetIcon(_iconCache->DeleteIcon);
        float scale = 1.7f;
        buttonImg->image->transform->localScale = {scale, scale, scale};
        auto imageView = i2c::try_cast<HMUI::ImageView*>(buttonImg->image);
        if (imageView) {
            imageView->_skew = 0.18f;
        }

        BSML::parse_and_construct(IncludedAssets::deletemodal_bsml, parent, this);
    }

    void DeleteLevelButton::Dispose() {
        _levelSelect->LevelWasSelected -= {&DeleteLevelButton::LevelWasSelected, this};
        if (_songDelete) songcore_completion_free(_songDelete);
        _songDelete = nullptr;
    }

    void DeleteLevelButton::Tick() {
        if (_songDelete && songcore_completion_is_done(_songDelete)) {
            songcore_completion_free(_songDelete);
            _songDelete = nullptr;
            songcore_completion_free(songcore_refresh_songs(false));
        }
    }

    void DeleteLevelButton::UpdateButtonState() {
        _deleteButtonRoot->SetActive(_lastSelectedCustomLevel != nullptr);
    }

    void DeleteLevelButton::AttemptDeleteCurrentlySelectedLevel() {
        // can't delete a level that isn't custom
        if (!_lastSelectedCustomLevel) return;
        // we're still waiting for a delete to finish up
        if (_songDelete) return;
        _levelText->text = _lastSelectedCustomLevel->songName;
        _deleteModal->Show();
    }

    void DeleteLevelButton::CommitDelete() {
        if (!_lastSelectedCustomLevel || _songDelete) return;
        _songDelete = songcore_delete_song(_lastSelectedCustomLevel->customLevelPath);
        _deleteModal->Hide();
        _progressBar->ShowMessage("Deleting level!", 5);
    }

    void DeleteLevelButton::LevelWasSelected(LevelWasSelectedEventArgs const& eventArgs) {
        if (eventArgs.isCustom) {
            _lastSelectedCustomLevel = eventArgs.customBeatmapLevel;
        } else {
            _lastSelectedCustomLevel = nullptr;
        }
        UpdateButtonState();
    }
}
