//! The list behind the "?" button: what the selected difficulty needs and
//! says, and which mods keep the play button disabled. The texts are those of
//! `RequirementsListManager.cpp` on `main`, markup mistakes included.

use std::path::{Path, PathBuf};

use song_load_rs::details::{Color, Contributor, CustomColors, DifficultyDetails};

/// `songcore_rs_requirement_icon`.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Icon {
    HaveRequirement,
    MissingRequirement,
    HaveSuggestion,
    MissingSuggestion,
    Info,
    Warning,
    Colors,
    OneSaber,
    Standard,
    Environment,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Cell {
    pub text: String,
    pub sub_text: String,
    pub icon: Icon,
    /// An image to show instead of `icon`, if it loads.
    pub icon_path: Option<PathBuf>,
}

impl Cell {
    fn new(text: impl Into<String>, sub_text: impl Into<String>, icon: Icon) -> Self {
        Self {
            text: text.into(),
            sub_text: sub_text.into(),
            icon,
            icon_path: None,
        }
    }
}

/// What selecting a cell does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Nothing,
    ShowColors,
    UpdateOneSaberOverride,
}

/// The selected difficulty of a custom level.
pub struct Selection<'a> {
    pub details: &'a DifficultyDetails,
    pub contributors: &'a [Contributor],
    /// Has the images `contributors` name.
    pub level_folder: &'a Path,
    pub is_wip: bool,
    pub is_one_saber_override_disabled: bool,
}

/// A mod that keeps the play button disabled.
pub struct DisablingMod {
    pub id: String,
    pub reason: String,
}

#[derive(Default)]
pub struct RequirementsList {
    level_cells: Vec<Cell>,
    disabling_mod_cells: Vec<Cell>,
}

impl RequirementsList {
    /// `selection` is `None` for a level without custom data. The environment's
    /// name is only read if the list shows it.
    pub fn update_level(
        &mut self,
        selection: Option<&Selection>,
        is_capability_registered: impl Fn(&str) -> bool,
        read_environment_name: impl FnOnce() -> String,
    ) {
        self.level_cells = selection.map_or_else(Vec::new, |selection| {
            create_level_cells(selection, is_capability_registered, read_environment_name)
        });
    }

    pub fn update_disabling_mods(&mut self, mods: &[DisablingMod]) {
        self.disabling_mod_cells = create_disabling_mod_cells(mods);
    }

    /// The level's cells, then those of the mods.
    pub fn read_cells(&self) -> Vec<Cell> {
        [self.level_cells.as_slice(), &self.disabling_mod_cells].concat()
    }

    pub fn read_action(&self, index: usize) -> Action {
        let mut cells = self.level_cells.iter().chain(&self.disabling_mod_cells);
        match cells.nth(index).map(|cell| cell.icon) {
            Some(Icon::Colors) => Action::ShowColors,
            Some(Icon::OneSaber | Icon::Standard) => Action::UpdateOneSaberOverride,
            _ => Action::Nothing,
        }
    }
}

fn create_level_cells(
    selection: &Selection,
    is_capability_registered: impl Fn(&str) -> bool,
    read_environment_name: impl FnOnce() -> String,
) -> Vec<Cell> {
    let details = selection.details;
    let small = |text: &str| format!("<size=75%>{text}");
    let mut cells = Vec::new();

    cells.extend(details.requirements.iter().map(|requirement| {
        let (sub_text, icon) = if is_capability_registered(requirement) {
            ("Requirement Found", Icon::HaveRequirement)
        } else {
            ("Requirement Missing", Icon::MissingRequirement)
        };
        Cell::new(small(requirement), sub_text, icon)
    }));

    cells.extend(selection.contributors.iter().map(|contributor| {
        let has_icon = !contributor.icon_path.as_os_str().is_empty();
        Cell {
            icon_path: has_icon.then(|| selection.level_folder.join(&contributor.icon_path)),
            ..Cell::new(small(&contributor.name), &contributor.role, Icon::Info)
        }
    }));

    if selection.is_wip {
        let text = small("WIP Level. Please Play in Practice Mode");
        cells.push(Cell::new(text, "Warning", Icon::Warning));
    }

    if details.custom_colors.is_some() {
        cells.push(Cell::new(
            small("Custom Colors Available"),
            "Click here to preview & enable or disable it.",
            Icon::Colors,
        ));
    }

    let warnings = details.warnings.iter();
    cells.extend(warnings.map(|warning| Cell::new(small(warning), "Warning", Icon::Warning)));
    let information = details.information.iter();
    cells.extend(information.map(|text| Cell::new(small(text), "Info", Icon::Info)));

    cells.extend(details.suggestions.iter().map(|suggestion| {
        let (sub_text, icon) = if is_capability_registered(suggestion) {
            ("Suggestion Found", Icon::HaveSuggestion)
        } else {
            ("Suggestion Missing", Icon::MissingSuggestion)
        };
        Cell::new(suggestion, sub_text, icon)
    }));

    if let Some(one_saber) = details.one_saber {
        let (saber_count, icon) = if one_saber {
            ("Forced One Saber", Icon::OneSaber)
        } else {
            ("Forced Standard", Icon::Standard)
        };
        let (state, action) = if selection.is_one_saber_override_disabled {
            ("[<color=#ff5072>Disabled</color]", "enable")
        } else {
            ("[<color=#89ff89>Enabled</color]", "disable")
        };
        cells.push(Cell::new(
            small(&format!("{saber_count} {state}")),
            format!("Map changes saber count, click here to {action}"),
            icon,
        ));
    }

    if !cells.is_empty() {
        let name = read_environment_name();
        cells.push(Cell::new(small("Environment"), name, Icon::Environment));
    }
    cells
}

fn create_disabling_mod_cells(mods: &[DisablingMod]) -> Vec<Cell> {
    if mods.is_empty() {
        return Vec::new();
    }
    let title = Cell::new(
        "Play button disabled",
        "The following mods are responsible:",
        Icon::Warning,
    );
    let mods = mods.iter().map(|disabling| {
        let reason = match disabling.reason.as_str() {
            "" => "No reason given",
            reason => reason,
        };
        Cell::new(&disabling.id, reason, Icon::Warning)
    });
    std::iter::once(title).chain(mods).collect()
}

/// `songcore_rs_color_preview`: a map's colors, for the game's
/// `ColorSchemeView`.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ColorPreview {
    pub saber_left: Color,
    pub saber_right: Color,
    pub environment_left: Color,
    pub environment_right: Color,
    pub environment_left_boost: Color,
    pub environment_right_boost: Color,
    pub obstacle: Color,
}

/// Colors the map does not set are a transparent grey.
pub fn create_color_preview(colors: &CustomColors) -> ColorPreview {
    const NOT_SET: Color = Color {
        r: 0.5,
        g: 0.5,
        b: 0.5,
        a: 0.25,
    };
    ColorPreview {
        saber_left: colors.color_left.unwrap_or(NOT_SET),
        saber_right: colors.color_right.unwrap_or(NOT_SET),
        environment_left: colors.env_color_left.unwrap_or(NOT_SET),
        environment_right: colors.env_color_right.unwrap_or(NOT_SET),
        environment_left_boost: colors.env_color_left_boost.unwrap_or(NOT_SET),
        environment_right_boost: colors.env_color_right_boost.unwrap_or(NOT_SET),
        obstacle: colors.obstacle_color.unwrap_or(NOT_SET),
    }
}
