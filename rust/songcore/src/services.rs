//! The Zenject bindings that `main.cpp` and `UI/Register.cpp` used to make,
//! in the order they made them, now that only the classes are still C++.

use lapiz_rs::Zenjector;
use log::error;

use crate::runtime;
use crate::zenject::{self, Container, Location, Service};

/// `id` and `version` are the ones the mod gives scotland2.
pub fn install(id: &str, version: &str) {
    let zenjector = match Zenjector::get(id, version, 0) {
        Ok(zenjector) => zenjector,
        Err(e) => return error!("Cannot get the zenjector: {e}"),
    };
    // First, because the song loader starts a refresh as soon as it can.
    if let Err(e) = zenjector.install(Location::APP, runtime::install) {
        return error!("Cannot install the main-thread executor: {e}");
    }
    zenject::install(zenjector, Location::APP, bind_app);
    zenject::install(zenjector, Location::MENU, bind_menu);
    zenject::install(zenjector, Location::GAME_CORE, bind_game_core);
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
///
/// TODO: set `overrides` from this callback and drop both C++ classes; `songs`
/// already has the level details they read. Blocked: they clear the overrides
/// in `Dispose`, and lapiz_rs has no callback for when a container is disposed.
fn bind_game_core(container: Container) {
    zenject::bind(container, Service::RotationSpawnLinesOverride);
    zenject::bind(container, Service::OneSaberOverride);
}
