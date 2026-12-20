//! lapiz's `Zenjector::Install` with a callback, from Rust.
//!
//! The classes stay C++ custom types, so `bind` names them by a tag that
//! `cpp/src/RustBridge.cpp` maps back to the C++ type. Only the locations and
//! the binding order, which used to be in `main.cpp`, are decided here.

use std::ffi::c_void;

use bs_cordl::Zenject::DiContainer;
use quest_hook::libil2cpp::Gc;

use crate::bridge;

/// `Lapiz::Zenject::Location`.
#[repr(i32)]
#[derive(Clone, Copy)]
pub enum Location {
    App = 1,
    Menu = 2,
    GameCore = 64,
}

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

extern "C" fn call_install(context: *mut c_void, container: Container) {
    // SAFETY: `install` passes a `fn(Container)` as the context.
    let function: fn(Container) = unsafe { std::mem::transmute(context) };
    function(container);
}

/// Calls `function` with each `DiContainer` at `location` while its scene
/// installs.
pub fn install(location: Location, function: fn(Container)) {
    unsafe { bridge::sc_zenject_install(location as i32, call_install, function as *mut c_void) }
}

/// `BindInterfacesAndSelfTo(service).AsSingle().NonLazy()`.
pub fn bind(container: Container, service: Service) {
    unsafe { bridge::sc_zenject_bind(container, service as i32) }
}
