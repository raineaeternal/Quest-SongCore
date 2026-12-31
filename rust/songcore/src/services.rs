//! The Zenject bindings that `main.cpp` and `UI/Register.cpp` used to make,
//! in the order they made them, now that only the classes are still C++.

use bs_cordl::Zenject::DiContainer;
use lapiz_rs::task::MainThreadScopedExecutor;
use lapiz_rs::{ModInfo, Zenjector};
use log::error;
use quest_hook::libil2cpp::NonNullGc;

use crate::hooks;
use crate::zenject::{self, Location, Service};

/// `mod_info` is the one the mod gives scotland2.
pub fn install(mod_info: &ModInfo) {
    let zenjector = match Zenjector::get(mod_info) {
        Ok(zenjector) => zenjector,
        Err(e) => return error!("Cannot get the zenjector: {e}"),
    };
    // First, because the song loader needs it.
    let executor_owner = mod_info.clone();
    let installed = zenjector.install(Location::APP, move |container| {
        if let Err(e) = MainThreadScopedExecutor::get(container, &executor_owner) {
            error!("Cannot bind the main-thread executor: {e}");
        }
    });
    if let Err(e) = installed {
        error!("Cannot install the main-thread executor: {e}");
    }
    zenject::install(zenjector, Location::APP, bind_app);
    zenject::install(zenjector, Location::MENU, bind_menu);
    zenject::install(zenjector, Location::GAME_CORE, bind_game_core);
    // After the services they inject.
    install_in(zenjector, Location::APP, hooks::install_app);
    install_in(zenjector, Location::MENU, hooks::install_menu);
    install_in(zenjector, Location::GAME_CORE, hooks::install_game_core);
}

fn install_in(zenjector: Zenjector, location: Location, function: fn(&mut DiContainer)) {
    if let Err(e) = zenjector.install(location, function) {
        error!("Cannot install into {location:?}: {e}");
    }
}

/// `RuntimeSongLoader` owns the `songs::SongLoader`, which has the
/// characteristics too.
fn bind_app(container: NonNullGc<DiContainer>) {
    zenject::bind(container, Service::RuntimeSongLoader);
    zenject::bind(container, Service::IconCache);
}

fn bind_menu(container: NonNullGc<DiContainer>) {
    zenject::bind(container, Service::NavigationControllerUpdater);
    zenject::bind(container, Service::PlayButtonsUpdater);
    zenject::bind(container, Service::RequirementsListManager);
    zenject::bind(container, Service::ColorsOptions);
    zenject::bind(container, Service::ProgressBar);
    zenject::bind(container, Service::DeleteLevelButton);
    zenject::bind(container, Service::RefreshSongButton);
    zenject::bind(container, Service::LevelSelect);
    zenject::bind(container, Service::ObstacleMergingOverride);
}

/// The overrides read the level in their constructors, see `overrides`.
fn bind_game_core(container: NonNullGc<DiContainer>) {
    zenject::bind(container, Service::RotationSpawnLinesOverride);
    zenject::bind(container, Service::OneSaberOverride);
}
