#pragma once

#include <span>

#include "custom-types/macros.hpp"
#include "songcore_rs.h"
#include "Zenject/IInitializable.hpp"
#include "System/IDisposable.hpp"

#include "UnityEngine/UI/Button.hpp"
#include "UnityEngine/GameObject.hpp"
#include "GlobalNamespace/StandardLevelDetailViewController.hpp"
#include "SongLoader/CustomBeatmapLevel.hpp"

#include "LevelSelect.hpp"
#include "IconCache.hpp"
#include "ColorsOptions.hpp"

#include "bsml/BSML/Components/CustomListTableData.hpp"
#include "bsml/BSML/Components/ModalView.hpp"

// Draws the list that Rust makes, see rust/song_ui_rs/src/requirements.rs.
DECLARE_CLASS_CODEGEN_INTERFACES(SongCore::UI, RequirementsListManager, System::Object, Zenject::IInitializable*, System::IDisposable*) {
    DECLARE_CTOR(ctor, GlobalNamespace::StandardLevelDetailViewController* levelDetailViewController, ColorsOptions* colorsOptions, LevelSelect* levelSelect, IconCache* _iconCache);

    DECLARE_INSTANCE_FIELD_PRIVATE(GlobalNamespace::StandardLevelDetailViewController*, _levelDetailViewController);
    DECLARE_INSTANCE_FIELD_PRIVATE(ColorsOptions*, _colorsOptions);
    DECLARE_INSTANCE_FIELD_PRIVATE(LevelSelect*, _levelSelect);
    DECLARE_INSTANCE_FIELD_PRIVATE(IconCache*, _iconCache);

    DECLARE_INSTANCE_FIELD_PRIVATE(UnityEngine::UI::Button*, _requirementButton);
    DECLARE_INSTANCE_FIELD_PRIVATE(BSML::CustomListTableData*, _listTableData);
    DECLARE_INSTANCE_FIELD_PRIVATE(BSML::ModalView*, _requirementModal);
    DECLARE_INSTANCE_FIELD_PRIVATE(UnityEngine::Vector3, _modalPosition);
    DECLARE_INSTANCE_FIELD_PRIVATE(System::Action*, _showColorsOnModalHideAction);

    DECLARE_INSTANCE_FIELD_PRIVATE(ListW<BSML::CustomCellInfo*>, _displayCells);

    DECLARE_OVERRIDE_METHOD_MATCH(void, Initialize, &Zenject::IInitializable::Initialize);
    DECLARE_OVERRIDE_METHOD_MATCH(void, Dispose, &System::IDisposable::Dispose);

    DECLARE_INSTANCE_METHOD(void, ShowRequirements);

    DECLARE_INSTANCE_METHOD(void, RequirementCellSelected, HMUI::TableView* tableView, int cellIndex);
    DECLARE_INSTANCE_METHOD(ListW<BSML::CustomCellInfo*>, get_requirementsCells);
    private:
        songcore_rs_requirements* _requirements;

        static void CellsSink(void* context, songcore_rs_requirement_cell const* cells, size_t count);
        void UpdateCells(std::span<songcore_rs_requirement_cell const> cells);
        UnityEngine::Sprite* ReadIcon(songcore_rs_requirement_cell const& cell);

        void LevelWasSelected(LevelWasSelectedEventArgs const& eventArgs);
        void ShowColorsOptions();
};