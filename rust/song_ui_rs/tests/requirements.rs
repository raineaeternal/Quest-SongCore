use std::path::{Path, PathBuf};

use song_load_rs::details::{Color, Contributor, CustomColors, DifficultyDetails};
use song_ui_rs::requirements::{
    Action, Cell, DisablingMod, Icon, RequirementsList, Selection, create_color_preview,
};

fn selection<'a>(details: &'a DifficultyDetails, contributors: &'a [Contributor]) -> Selection<'a> {
    Selection {
        details,
        contributors,
        level_folder: Path::new("/levels/map"),
        is_wip: false,
        is_one_saber_override_disabled: false,
    }
}

fn update(list: &mut RequirementsList, selection: &Selection) {
    let is_registered = |capability: &str| capability == "Chroma";
    list.update_level(Some(selection), is_registered, || "Big Mirror".to_owned());
}

fn cell(text: &str, sub_text: &str, icon: Icon) -> Cell {
    Cell {
        text: text.to_owned(),
        sub_text: sub_text.to_owned(),
        icon,
        icon_path: None,
    }
}

fn disabling(id: &str, reason: &str) -> DisablingMod {
    DisablingMod {
        id: id.to_owned(),
        reason: reason.to_owned(),
    }
}

#[test]
fn shows_everything_in_the_order_of_the_cpp() {
    let names = |names: &[&str]| names.iter().map(|name| name.to_string()).collect();
    let details = DifficultyDetails {
        requirements: names(&["Chroma", "Noodle Extensions"]),
        suggestions: names(&["Chroma", "Cinema"]),
        warnings: names(&["Flashing"]),
        information: names(&["Hello"]),
        one_saber: Some(true),
        custom_colors: Some(CustomColors::default()),
        ..Default::default()
    };
    let contributors = [
        Contributor {
            name: "Ann".to_owned(),
            role: "Mapper".to_owned(),
            icon_path: "ann.png".into(),
        },
        Contributor {
            name: "Bo".to_owned(),
            role: "Lighter".to_owned(),
            icon_path: PathBuf::new(),
        },
    ];
    let mut list = RequirementsList::default();
    update(
        &mut list,
        &Selection {
            is_wip: true,
            ..selection(&details, &contributors)
        },
    );

    let expected = [
        cell("<size=75%>Chroma", "Requirement Found", Icon::HaveRequirement),
        cell("<size=75%>Noodle Extensions", "Requirement Missing", Icon::MissingRequirement),
        Cell {
            icon_path: Some("/levels/map/ann.png".into()),
            ..cell("<size=75%>Ann", "Mapper", Icon::Info)
        },
        cell("<size=75%>Bo", "Lighter", Icon::Info),
        cell("<size=75%>WIP Level. Please Play in Practice Mode", "Warning", Icon::Warning),
        cell(
            "<size=75%>Custom Colors Available",
            "Click here to preview & enable or disable it.",
            Icon::Colors,
        ),
        cell("<size=75%>Flashing", "Warning", Icon::Warning),
        cell("<size=75%>Hello", "Info", Icon::Info),
        cell("Chroma", "Suggestion Found", Icon::HaveSuggestion),
        cell("Cinema", "Suggestion Missing", Icon::MissingSuggestion),
        cell(
            "<size=75%>Forced One Saber [<color=#89ff89>Enabled</color]",
            "Map changes saber count, click here to disable",
            Icon::OneSaber,
        ),
        cell("<size=75%>Environment", "Big Mirror", Icon::Environment),
    ];
    assert_eq!(list.read_cells(), expected);

    let actions: Vec<Action> = (0..=expected.len()).map(|index| list.read_action(index)).collect();
    for (index, action) in actions.into_iter().enumerate() {
        let expected = match index {
            5 => Action::ShowColors,
            10 => Action::UpdateOneSaberOverride,
            _ => Action::Nothing,
        };
        assert_eq!(action, expected, "cell {index}");
    }
}

#[test]
fn shows_a_disabled_standard_override() {
    let details = DifficultyDetails {
        one_saber: Some(false),
        ..Default::default()
    };
    let mut list = RequirementsList::default();
    update(
        &mut list,
        &Selection {
            is_one_saber_override_disabled: true,
            ..selection(&details, &[])
        },
    );
    assert_eq!(
        list.read_cells()[0],
        cell(
            "<size=75%>Forced Standard [<color=#ff5072>Disabled</color]",
            "Map changes saber count, click here to enable",
            Icon::Standard,
        )
    );
    assert_eq!(list.read_action(0), Action::UpdateOneSaberOverride);
}

#[test]
fn a_level_with_nothing_to_say_is_empty() {
    let details = DifficultyDetails::default();
    let mut list = RequirementsList::default();
    list.update_level(
        Some(&selection(&details, &[])),
        |_| true,
        || panic!("the environment is not shown"),
    );
    assert!(list.read_cells().is_empty());
}

#[test]
fn disabling_mods_follow_the_level_and_outlast_it() {
    let details = DifficultyDetails {
        warnings: vec!["Flashing".to_owned()],
        ..Default::default()
    };
    let mut list = RequirementsList::default();
    list.update_disabling_mods(&[disabling("a", "Because"), disabling("b", "")]);
    let mods = [
        cell("Play button disabled", "The following mods are responsible:", Icon::Warning),
        cell("a", "Because", Icon::Warning),
        cell("b", "No reason given", Icon::Warning),
    ];
    assert_eq!(list.read_cells(), mods);

    update(&mut list, &selection(&details, &[]));
    assert_eq!(list.read_cells().len(), 5);
    assert_eq!(list.read_cells()[2..], mods);

    list.update_level(None, |_| true, String::new);
    assert_eq!(list.read_cells(), mods);

    list.update_disabling_mods(&[]);
    assert!(list.read_cells().is_empty());
}

#[test]
fn colors_that_are_not_set_are_grey() {
    let red = Color { r: 1.0, g: 0.0, b: 0.0, a: 1.0 };
    let preview = create_color_preview(&CustomColors {
        color_left: Some(red),
        ..Default::default()
    });
    assert_eq!(preview.saber_left, red);
    assert_eq!(preview.obstacle, Color { r: 0.5, g: 0.5, b: 0.5, a: 0.25 });
}
