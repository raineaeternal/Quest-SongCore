#include "UI/RequirementsListManager.hpp"

#include "Utils/Guard.hpp"
#include "GlobalNamespace/StandardLevelDetailView.hpp"
#include "GlobalNamespace/EnvironmentName.hpp"
#include "UnityEngine/Transform.hpp"
#include "UnityEngine/RectTransform.hpp"

#include "songcore_rs.h"
#include "assets.hpp"
#include "bsml/BSML.hpp"
#include "bsml/Helpers/delegates.hpp"

#include <string_view>

DEFINE_TYPE(SongCore::UI, RequirementsListManager);

static inline UnityEngine::Vector3 operator*(UnityEngine::Vector3 vec, float v) {
    return {
        vec.x * v,
        vec.y * v,
        vec.z * v
    };
}

namespace SongCore::UI {
    void RequirementsListManager::ctor(GlobalNamespace::StandardLevelDetailViewController* levelDetailViewController, ColorsOptions* colorsOptions, LevelSelect* levelSelect, IconCache* iconCache) {
        INVOKE_CTOR();
        _levelDetailViewController = levelDetailViewController;
        _colorsOptions = colorsOptions;
        _levelSelect = levelSelect;
        _iconCache = iconCache;

        _displayCells = ListW<BSML::CustomCellInfo*>::New();
        _requirements = nullptr;

        _showColorsOnModalHideAction = BSML::MakeSystemAction<>(std::bind(&RequirementsListManager::ShowColorsOptions, this));
    }

    void RequirementsListManager::Initialize() {
        auto levelDetailView = _levelDetailViewController->_standardLevelDetailView;
        auto toggleRect = levelDetailView->_favoriteToggle->transform.cast<UnityEngine::RectTransform>();

        BSML::parse_and_construct("<bg><action-button id='_requirementButton' text='?' anchor-pos-x='43' anchor-pos-y='10' pref-width='12' pref-height='9' on-click='ShowRequirements'/></bg>", toggleRect->parent, this);
        _requirementButton->transform->parent->localScale *= 0.7f;
        _colorsOptions->onModalHide = std::bind(&RequirementsListManager::ShowRequirements, this);

        toggleRect->anchoredPosition = {3, -8};
        toggleRect->sizeDelta = {10, 5};

        _requirements = songcore_rs_requirements_create(&RequirementsListManager::CellsSink, this);
        _levelSelect->LevelWasSelected += {&RequirementsListManager::LevelWasSelected, this};
    }

    void RequirementsListManager::Dispose() {
        _levelSelect->LevelWasSelected -= {&RequirementsListManager::LevelWasSelected, this};
        songcore_rs_requirements_delete(_requirements);
        _requirements = nullptr;
    }

    void RequirementsListManager::CellsSink(void* context, songcore_rs_requirement_cell const* cells, size_t count) {
        Guard("Showing the requirements", [&] {
            static_cast<RequirementsListManager*>(context)->UpdateCells({cells, count});
        });
    }

    void RequirementsListManager::UpdateCells(std::span<songcore_rs_requirement_cell const> cells) {
        _displayCells.clear();
        for (auto& cell : cells) {
            _displayCells.push_back(BSML::CustomCellInfo::construct(
                std::string_view(cell.text, cell.text_length),
                std::string_view(cell.sub_text, cell.sub_text_length),
                ReadIcon(cell)
            ));
        }
        _requirementButton->gameObject->SetActive(!_displayCells.empty());
    }

    UnityEngine::Sprite* RequirementsListManager::ReadIcon(songcore_rs_requirement_cell const& cell) {
        if (cell.icon_path) {
            if (auto icon = _iconCache->GetIconForPath(cell.icon_path)) return icon;
        }
        switch (cell.icon) {
            case SONGCORE_RS_ICON_HAVE_REQUIREMENT: return _iconCache->HaveReqIcon;
            case SONGCORE_RS_ICON_MISSING_REQUIREMENT: return _iconCache->MissingReqIcon;
            case SONGCORE_RS_ICON_HAVE_SUGGESTION: return _iconCache->HaveSuggestionIcon;
            case SONGCORE_RS_ICON_MISSING_SUGGESTION: return _iconCache->MissingSuggestionIcon;
            case SONGCORE_RS_ICON_INFO: return _iconCache->InfoIcon;
            case SONGCORE_RS_ICON_WARNING: return _iconCache->WarningIcon;
            case SONGCORE_RS_ICON_COLORS: return _iconCache->ColorsIcon;
            case SONGCORE_RS_ICON_ONE_SABER: return _iconCache->OneSaberIcon;
            case SONGCORE_RS_ICON_STANDARD: return _iconCache->StandardIcon;
            case SONGCORE_RS_ICON_ENVIRONMENT: return _iconCache->EnvironmentIcon;
        }
        return nullptr;
    }

    static System::String* ReadEnvironmentName(void* context) {
        return Guard("Reading the environment name", [&] () -> System::String* {
            auto& eventArgs = *static_cast<LevelWasSelectedEventArgs const*>(context);
            auto& key = eventArgs.beatmapKey;
            return eventArgs.beatmapLevel->GetEnvironmentName(key.gameplayType, key.characteristic, key.difficulty)._environmentName;
        });
    }

    void RequirementsListManager::LevelWasSelected(LevelWasSelectedEventArgs const& eventArgs) {
        std::string levelFolder;
        if (eventArgs.isCustom) levelFolder = eventArgs.customBeatmapLevel->customLevelPath;

        songcore_rs_color_preview colors;
        bool hasColors = songcore_rs_requirements_update_level(
            _requirements,
            eventArgs.isCustom ? levelFolder.c_str() : nullptr,
            reinterpret_cast<songcore_rs_beatmap_key const*>(&eventArgs.beatmapKey),
            &ReadEnvironmentName,
            const_cast<LevelWasSelectedEventArgs*>(&eventArgs),
            &colors
        );
        if (hasColors) {
            _colorsOptions->Parse();
            _colorsOptions->SetColors(colors);
        }
    }

    void RequirementsListManager::ShowRequirements() {
        if (!_requirementModal) {
            BSML::parse_and_construct(IncludedAssets::requirements_bsml, _requirementButton->transform, this);
            _modalPosition = _requirementModal->transform->position;
        }

        _listTableData->tableView->ReloadData();
        _listTableData->tableView->ScrollToCellWithIdx(0, ::HMUI::TableView::ScrollPositionType::Beginning, true);

        _requirementModal->onHide = nullptr;
        _requirementModal->transform->position = _modalPosition;
        _requirementModal->Show();
    }

    void RequirementsListManager::ShowColorsOptions() {
        _colorsOptions->Show();
    }

    void RequirementsListManager::RequirementCellSelected(HMUI::TableView* tableView, int cellIndex) {
        switch (songcore_rs_requirements_select(_requirements, cellIndex)) {
            case SONGCORE_RS_MODAL_KEEP:
                break;
            case SONGCORE_RS_MODAL_SHOW_COLORS:
                _requirementModal->HMUI::ModalView::Hide(false, _showColorsOnModalHideAction);
                break;
            case SONGCORE_RS_MODAL_HIDE:
                _requirementModal->Hide();
                break;
        }
        _listTableData->tableView->ClearSelection();
    }

    ListW<BSML::CustomCellInfo*> RequirementsListManager::get_requirementsCells() {
        return _displayCells;
    }
}
