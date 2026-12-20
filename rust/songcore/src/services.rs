//! The Zenject bindings that `main.cpp` and `UI/Register.cpp` used to make,
//! in the order they made them, now that only the classes are still C++.

use crate::zenject::{self, Container, Location, Service};

pub fn install() {
    zenject::install(Location::App, bind_app);
    zenject::install(Location::Menu, bind_menu);
    zenject::install(Location::GameCore, bind_game_core);
}

/// Capabilities and the play button are module state now, so the classes the
/// C++ bound for them are gone; `Characteristics` state moved to
/// `characteristics`, initialized by the C++ `LevelLoader`.
fn bind_app(container: Container) {
    zenject::bind(container, Service::LevelLoader);
    zenject::bind(container, Service::RuntimeSongLoader);
    zenject::bind(container, Service::IconCache);
}

fn bind_menu(container: Container) {
    zenject::bind(container, Service::NavigationControllerUpdater);
    zenject::bind(container, Service::PlayButtonsUpdater);
    zenject::bind(container, Service::RequirementsListManager);
    zenject::bind(container, Service::ColorsOptions);
    zenject::bind(container, Service::ProgressBar);
    zenject::bind(container, Service::DeleteLevelButton);
    zenject::bind(container, Service::RefreshSongButton);
    zenject::bind(container, Service::LevelSelect);
}

/// The overrides do their work in their ctors, as they did in C++.
fn bind_game_core(container: Container) {
    zenject::bind(container, Service::RotationSpawnLinesOverride);
    zenject::bind(container, Service::OneSaberOverride);
}
