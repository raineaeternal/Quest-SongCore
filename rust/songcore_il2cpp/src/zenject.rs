//! lapiz's `Zenjector::Install` with a callback.

use std::ffi::c_void;

use crate::{Class, Object, ffi};

/// `Lapiz::Zenject::Location`.
#[repr(i32)]
#[derive(Clone, Copy)]
pub enum Location {
    App = 1,
    Menu = 2,
    GameCore = 64,
}

extern "C" fn call_install(context: *mut c_void, container: Object) {
    // SAFETY: `install` passes a `fn(Object)` as the context.
    let function: fn(Object) = unsafe { std::mem::transmute(context) };
    function(container);
}

/// Calls `function` with each `DiContainer` at `location` while its scene
/// installs.
pub fn install(location: Location, function: fn(Object)) {
    unsafe { ffi::sc_zenject_install(location as i32, call_install, function as *mut c_void) }
}

/// `BindInterfacesAndSelfTo(class).AsSingle().NonLazy()`.
pub fn bind(container: Object, class: Class) {
    unsafe { ffi::sc_zenject_bind(container, class) }
}

/// `Bind(class).FromInstance(instance).AsSingle()`.
pub fn bind_instance(container: Object, class: Class, instance: Object) {
    unsafe { ffi::sc_zenject_bind_instance(container, class, instance) }
}

/// Null when nothing is bound to `class`.
pub fn try_resolve(container: Object, class: Class) -> Object {
    unsafe { ffi::sc_zenject_try_resolve(container, class) }
}
