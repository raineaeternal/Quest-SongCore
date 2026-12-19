//! `RequirementsListManager.cpp`: the `?` button and the modal that lists a
//! custom level's requirements, contributors, warnings and the mods that
//! disable the play button.

use std::path::Path;
use std::sync::{Mutex, OnceLock};

use bs_cordl::HMUI::{TableView, TableView_ScrollPositionType};
use bs_cordl::System::Collections::Generic::List_1;
use log::error;
use quest_hook::libil2cpp::{Gc, Il2CppObject, SafePtr, Type, unsafe_impl_reference_type};
use songcore_core::level_select::{self, LevelWasSelected};
use songcore_core::registry::{self, DisablingMod};
use songcore_core::state::{config, update_config};
use songcore_core::{assets, util};
use songcore_il2cpp::class::{Registration, invoke_object, invoke_void, invoke_void_object_int};
use songcore_il2cpp::{Class, Object, bsml, delegate};

use crate::colors;
use crate::host::{self, HostMethod, HostSpec, INT32, TypeRef, VOID};
use crate::icons::{self, Icon};
use crate::unity::{self, Obj};

/// `BSML.CustomCellInfo`, only handled by pointer.
#[repr(C)]
pub struct CustomCellInfo {
    object: Il2CppObject,
}
unsafe_impl_reference_type!(in quest_hook::libil2cpp for CustomCellInfo => "BSML" . "CustomCellInfo");

impl AsRef<Il2CppObject> for CustomCellInfo {
    fn as_ref(&self) -> &Il2CppObject {
        &self.object
    }
}

impl AsMut<Il2CppObject> for CustomCellInfo {
    fn as_mut(&mut self) -> &mut Il2CppObject {
        &mut self.object
    }
}

type CellList = List_1<Gc<CustomCellInfo>>;

/// What selecting a cell does.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Action {
    None,
    ShowColors,
    ToggleOneSaber,
}

struct Cell {
    info: unity::Safe,
    action: Action,
}

struct State {
    host: unity::Safe,
    display_cells: SafePtr<CellList>,
    display_actions: Vec<Action>,
    level_info_cells: Vec<Cell>,
    disabling_mod_info_cells: Vec<Cell>,
    show_colors_action: Option<unity::Safe>,
    modal_position: Option<[f32; 3]>,
    subscriptions: [u64; 2],
}

static STATE: Mutex<Option<State>> = Mutex::new(None);
static REGISTRATION: OnceLock<Option<Registration>> = OnceLock::new();

fn cell_list_class() -> Class {
    Class(std::ptr::from_ref(<CellList as Type>::class()).cast_mut().cast())
}

static SPEC: HostSpec = HostSpec {
    name: c"RequirementsListManager",
    fields: &[
        (c"_requirementButton", TypeRef::Named(c"UnityEngine.UI", c"Button")),
        (c"_listTableData", TypeRef::Named(c"BSML", c"CustomListTableData")),
        (c"_requirementModal", TypeRef::Named(c"BSML", c"ModalView")),
    ],
    methods: &[
        HostMethod {
            name: c"ShowRequirements",
            pointer: show_requirements_method as *const _,
            invoker: invoke_void,
            params: &[],
            returns: VOID,
        },
        HostMethod {
            name: c"RequirementCellSelected",
            pointer: requirement_cell_selected as *const _,
            invoker: invoke_void_object_int,
            params: &[TypeRef::Named(c"HMUI", c"TableView"), INT32],
            returns: VOID,
        },
        HostMethod {
            name: c"get_requirementsCells",
            pointer: get_requirements_cells as *const _,
            invoker: invoke_object,
            params: &[],
            returns: TypeRef::Resolve(cell_list_class),
        },
    ],
};

fn host_object() -> Obj {
    STATE.lock().expect("the requirements lock is never poisoned").as_ref().map(|state| state.host.as_weak()).unwrap_or_default()
}

fn new_cell(text: &str, sub_text: &str, icon: Gc<bs_cordl::UnityEngine::Sprite>, action: Action) -> Option<Cell> {
    let info = unity::obj(unsafe { songcore_il2cpp::ffi::sc_bsml_cell_new() });
    let info = unity::safe(info)?;
    unity::set(info.as_weak(), c"text", util::cast(unity::string(text)));
    unity::set(info.as_weak(), c"subText", util::cast(unity::string(sub_text)));
    unity::set(info.as_weak(), c"icon", util::cast(icon));
    Some(Cell { info, action })
}

/// `controller` is the menu's `StandardLevelDetailViewController`.
pub fn initialize(controller: Obj) {
    let host = unity::obj(host::instantiate(&SPEC, &REGISTRATION));
    let display_cells = CellList::New_0().ok().filter(|list| !list.is_null());
    let (Some(controller), Some(host), Some(display_cells)) =
        (unity::safe(controller), unity::safe(host), display_cells.map(SafePtr::new))
    else {
        error!("RequirementsListManager could not start");
        return;
    };
    let show_colors_action = unity::safe(unity::obj(delegate::action(colors::show)));
    let subscriptions = [
        level_select::LEVEL_WAS_SELECTED.subscribe(level_was_selected),
        registry::PLAY_BUTTON_DISABLING_MODS_CHANGED.subscribe(|mods| {
            let mods = mods.clone();
            songcore_il2cpp::main_thread::schedule(move || play_button_disabling_mods_changed(&mods));
        }),
    ];
    *STATE.lock().expect("the requirements lock is never poisoned") = Some(State {
        host: host.clone(),
        display_cells,
        display_actions: Vec::new(),
        level_info_cells: Vec::new(),
        disabling_mod_info_cells: Vec::new(),
        show_colors_action,
        modal_position: None,
        subscriptions,
    });

    let level_detail_view = unity::get(controller.as_weak(), c"_standardLevelDetailView");
    let toggle_rect = unity::transform(unity::get(level_detail_view, c"_favoriteToggle"));
    let parent: Obj = unity::call(toggle_rect, "get_parent", ()).unwrap_or_default();
    bsml::parse(
        "<bg><action-button id='_requirementButton' text='?' anchor-pos-x='43' anchor-pos-y='10' pref-width='12' pref-height='9' on-click='ShowRequirements'/></bg>",
        unity::handle(parent),
        unity::handle(host.as_weak()),
    );
    let button_parent: Obj =
        unity::call(unity::transform(unity::get(host.as_weak(), c"_requirementButton")), "get_parent", ())
            .unwrap_or_default();
    let scale: Option<bs_cordl::UnityEngine::Vector3> = unity::call(button_parent, "get_localScale", ());
    if let Some(scale) = scale {
        let scaled = bs_cordl::UnityEngine::Vector3 { x: scale.x * 0.7, y: scale.y * 0.7, z: scale.z * 0.7 };
        unity::call_void(button_parent, "set_localScale", (scaled,));
    }
    colors::set_on_modal_hide(Some(show_requirements));

    unity::set_vector2(toggle_rect, "set_anchoredPosition", [3.0, -8.0]);
    unity::set_vector2(toggle_rect, "set_sizeDelta", [10.0, 5.0]);

    play_button_disabling_mods_changed(&registry::disabling_mods());
}

pub fn dispose() {
    if let Some(state) = STATE.lock().expect("the requirements lock is never poisoned").take() {
        level_select::LEVEL_WAS_SELECTED.unsubscribe(state.subscriptions[0]);
        registry::PLAY_BUTTON_DISABLING_MODS_CHANGED.unsubscribe(state.subscriptions[1]);
    }
    colors::set_on_modal_hide(None);
}

fn update_display(change: impl FnOnce(&mut State)) {
    let button = {
        let mut guard = STATE.lock().expect("the requirements lock is never poisoned");
        let Some(state) = guard.as_mut() else {
            return;
        };
        change(state);
        // UpdateDisplayCells
        let mut list = state.display_cells.as_weak();
        if let Some(list) = list.as_mut() {
            let _ = list.Clear();
            for cell in state.level_info_cells.iter().chain(&state.disabling_mod_info_cells) {
                let _ = list.Add(util::cast(cell.info.as_weak()));
            }
        }
        state.display_actions = state
            .level_info_cells
            .iter()
            .chain(&state.disabling_mod_info_cells)
            .map(|cell| cell.action)
            .collect();
        (unity::get(state.host.as_weak(), c"_requirementButton"), !state.display_actions.is_empty())
    };
    // UpdateRequirementButton
    unity::set_active(unity::game_object(button.0), button.1);
}

const SMALL: &str = "<size=75%>";

fn requirement_cells(selected: &LevelWasSelected) -> Vec<Cell> {
    let mut cells = Vec::new();
    if !selected.is_custom {
        return cells;
    }
    let (Some(level), Some(difficulty_details)) = (selected.custom_level.as_ref(), selected.difficulty_details()) else {
        return cells;
    };
    let mut push = |text: String, sub_text: &str, icon: Icon, action: Action| {
        cells.extend(new_cell(&text, sub_text, icons::icon(icon), action));
    };

    for requirement in &difficulty_details.requirements {
        let installed = registry::is_capability_registered(requirement);
        push(
            format!("{SMALL}{requirement}"),
            if installed { "Requirement Found" } else { "Requirement Missing" },
            if installed { Icon::HaveReq } else { Icon::MissingReq },
            Action::None,
        );
    }

    if let Some(details) = level.details.as_ref() {
        for contributor in &details.contributors {
            let mut icon = Gc::null();
            if !contributor.icon_path.as_os_str().is_empty() {
                icon = icons::icon_for_path(&Path::new(&level.path).join(&contributor.icon_path));
            }
            if icon.is_null() {
                icon = icons::icon(Icon::Info);
            }
            cells.extend(new_cell(&format!("{SMALL}{}", contributor.name), &contributor.role, icon, Action::None));
        }
    }

    let mut push = |text: String, sub_text: &str, icon: Icon, action: Action| {
        cells.extend(new_cell(&text, sub_text, icons::icon(icon), action));
    };

    if selected.is_wip {
        push(format!("{SMALL}WIP Level. Please Play in Practice Mode"), "Warning", Icon::Warning, Action::None);
    }

    if let Some(custom_colors) = &difficulty_details.custom_colors {
        push(
            format!("{SMALL}Custom Colors Available"),
            "Click here to preview & enable or disable it.",
            Icon::Colors,
            Action::ShowColors,
        );
        colors::parse();
        colors::set_colors(custom_colors);
    }

    for warning in &difficulty_details.warnings {
        push(format!("{SMALL}{warning}"), "Warning", Icon::Warning, Action::None);
    }

    for information in &difficulty_details.information {
        push(format!("{SMALL}{information}"), "Info", Icon::Info, Action::None);
    }

    for suggestion in &difficulty_details.suggestions {
        let installed = registry::is_capability_registered(suggestion);
        push(
            suggestion.clone(),
            if installed { "Suggestion Found" } else { "Suggestion Missing" },
            if installed { Icon::HaveSuggestion } else { Icon::MissingSuggestion },
            Action::None,
        );
    }

    if let Some(one_saber) = difficulty_details.one_saber {
        let disabled = config().disable_one_saber_override;
        let enabled_text = if disabled { "[<color=#ff5072>Disabled</color]" } else { "[<color=#89ff89>Enabled</color]" };
        let enable_sub_text = if disabled { "enable" } else { "disable" };
        let saber_count_text = if one_saber { "Forced One Saber" } else { "Forced Standard" };
        push(
            format!("{SMALL}{saber_count_text} {enabled_text}"),
            &format!("Map changes saber count, click here to {enable_sub_text}"),
            if one_saber { Icon::OneSaber } else { Icon::Standard },
            Action::ToggleOneSaber,
        );
    }

    if !cells.is_empty() {
        let environment = level.environment_name(&selected.beatmap_key);
        cells.extend(new_cell(
            &format!("{SMALL}Environment"),
            &environment,
            icons::icon(Icon::Environment),
            Action::None,
        ));
    }
    cells
}

fn level_was_selected(selected: &LevelWasSelected) {
    let cells = requirement_cells(selected);
    update_display(|state| state.level_info_cells = cells);
}

fn play_button_disabling_mods_changed(mods: &[DisablingMod]) {
    let mut cells = Vec::new();
    if !mods.is_empty() {
        let warning = icons::icon(Icon::Warning);
        cells.extend(new_cell("Play button disabled", "The following mods are responsible:", warning, Action::None));
        for info in mods {
            let reason = if info.reason.is_empty() { "No reason given" } else { &info.reason };
            cells.extend(new_cell(&info.mod_id, reason, warning, Action::None));
        }
    }
    update_display(|state| state.disabling_mod_info_cells = cells);
}

fn table_view() -> Gc<TableView> {
    util::cast(unity::get(unity::get(host_object(), c"_listTableData"), c"tableView"))
}

fn show_requirements() {
    let host = host_object();
    if host.is_null() {
        return;
    }
    if unity::get(host, c"_requirementModal").is_null() {
        let button = unity::transform(unity::get(host, c"_requirementButton"));
        bsml::parse(assets::REQUIREMENTS_BSML, unity::handle(button), unity::handle(host));
        let position = unity::position(unity::transform(unity::get(host, c"_requirementModal")));
        if let Some(state) = STATE.lock().expect("the requirements lock is never poisoned").as_mut() {
            state.modal_position = position;
        }
    }

    let mut table_view = table_view();
    if let Some(table_view) = table_view.as_mut() {
        let _ = table_view.ReloadData();
        let _ = table_view.ScrollToCellWithIdx(0, TableView_ScrollPositionType::Beginning, true);
    }

    let modal = unity::get(host, c"_requirementModal");
    bsml::set_on_hide(unity::handle(modal), None);
    let position = STATE.lock().expect("the requirements lock is never poisoned").as_ref().and_then(|state| state.modal_position);
    if let Some(position) = position {
        unity::set_position(unity::transform(modal), position);
    }
    unity::call_void(modal, "Show", ());
}

extern "C" fn show_requirements_method(_: Object) {
    show_requirements();
}

extern "C" fn requirement_cell_selected(_: Object, _: Object, cell_index: i32) {
    let (action, show_colors_action) = {
        let state = STATE.lock().expect("the requirements lock is never poisoned");
        let Some(state) = state.as_ref() else {
            return;
        };
        let action = usize::try_from(cell_index)
            .ok()
            .and_then(|index| state.display_actions.get(index).copied())
            .unwrap_or(Action::None);
        (action, unity::weak(&state.show_colors_action))
    };
    let modal = unity::get(host_object(), c"_requirementModal");
    match action {
        Action::ShowColors => unity::hide_modal(modal, show_colors_action),
        Action::ToggleOneSaber => {
            update_config(|config| {
                config.disable_one_saber_override = !config.disable_one_saber_override;
                true
            });
            unity::call_void(modal, "Hide", ());
        }
        Action::None => {}
    }
    if let Some(table_view) = table_view().as_mut() {
        let _ = table_view.ClearSelection();
    }
}

extern "C" fn get_requirements_cells(_: Object) -> Object {
    let list = STATE.lock().expect("the requirements lock is never poisoned").as_ref().map(|state| state.display_cells.as_weak()).unwrap_or_default();
    unity::handle(list)
}
