//! lapiz's `Zenjector::Install` with a callback, through lapiz_rs.
//!
//! The classes stay C++ custom types, so `bind` names them by a tag that
//! `cpp/src/RustBridge.cpp` maps back to the C++ type. Only the locations and
//! the binding order, which used to be in `main.cpp`, are decided here.

use std::ptr;

use bs_cordl::Zenject::DiContainer;
use lapiz_rs::Zenjector;
use log::error;
use quest_hook::libil2cpp::Gc;

use crate::bridge;

pub use lapiz_rs::Location;

/// The `DiContainer` of the scene being installed.
pub type Container = Gc<DiContainer>;

/// The SongCore classes Zenject constructs. Keep the order of the variants
/// and of `sc_zenject_bind`'s switch in step.
#[repr(i32)]
#[derive(Clone, Copy)]
pub enum Service {
    LevelLoader,
    RuntimeSongLoader,
    IconCache,
    NavigationControllerUpdater,
    PlayButtonsUpdater,
    RequirementsListManager,
    ColorsOptions,
    ProgressBar,
    DeleteLevelButton,
    RefreshSongButton,
    LevelSelect,
    RotationSpawnLinesOverride,
    OneSaberOverride,
}

/// Calls `function` with each `DiContainer` at `location` while its scene
/// installs.
pub fn install(zenjector: Zenjector, location: Location, function: fn(Container)) {
    // lapiz_rs and bs_cordl each declare `Zenject.DiContainer`; the object is
    // the same.
    let installed = zenjector.install(location, move |container| {
        function(Gc::from(ptr::from_mut(container).cast::<DiContainer>()))
    });
    if let Err(e) = installed {
        error!("Cannot install the bindings for {location:?}: {e}");
    }
}

/// `BindInterfacesAndSelfTo(service).AsSingle().NonLazy()`.
pub fn bind(container: Container, service: Service) {
    unsafe { bridge::sc_zenject_bind(container, service as i32) }
}
