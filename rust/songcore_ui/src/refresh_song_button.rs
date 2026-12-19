//! Port of `cpp/src/UI/RefreshSongButton.cpp`.

use std::ffi::c_void;
use std::sync::OnceLock;

use songcore_il2cpp::class::{
    ClassSpec, MethodSpec, Registration, invoke_void, invoke_void_object,
    register as register_class,
};
use songcore_il2cpp::{Method, Object, class, ffi, field, log_error, method};

use crate::ffi as bsml;

static REGISTRATION: OnceLock<Registration> = OnceLock::new();

const LOADER: &std::ffi::CStr = c"_runtimeSongLoader";
const BUTTON: &std::ffi::CStr = c"_menuButton";

pub(crate) fn register() {
    REGISTRATION.get_or_init(|| {
        let initializable = class(c"Zenject", c"IInitializable");
        let disposable = class(c"System", c"IDisposable");
        let loader = unsafe { ffi::sc_runtime_song_loader_class() };
        // Fields hold other mods' and SongCore's types; `object` is enough for
        // the garbage collector. The constructor parameter must be exact, since
        // Zenject injects by it.
        let object = class(c"System", c"Object");

        let spec = ClassSpec {
            namespace: c"SongCore.UI",
            name: c"RefreshSongButton",
            interfaces: &[initializable, disposable],
            fields: &[(LOADER, object), (BUTTON, object)],
            methods: &[
                MethodSpec {
                    name: c".ctor",
                    pointer: constructor as *const c_void,
                    invoker: invoke_void_object,
                    params: &[loader],
                    overrides: Method::NULL,
                    constructor: true,
                },
                MethodSpec {
                    name: c"Initialize",
                    pointer: initialize as *const c_void,
                    invoker: invoke_void,
                    params: &[],
                    overrides: method(initializable, c"Initialize", 0),
                    constructor: false,
                },
                MethodSpec {
                    name: c"Dispose",
                    pointer: dispose as *const c_void,
                    invoker: invoke_void,
                    params: &[],
                    overrides: method(disposable, c"Dispose", 0),
                    constructor: false,
                },
            ],
        };
        unsafe { register_class(&spec) }
    });
}

/// The `System.Type` to bind in Zenject, or null before registration.
pub fn system_type() -> Object {
    let class = REGISTRATION.get().map(|registration| registration.class());
    match class {
        Some(class) if !class.is_null() => unsafe { ffi::sc_system_type(class) },
        _ => {
            log_error("RefreshSongButton was not registered; Zenject cannot bind it");
            Object::NULL
        }
    }
}

fn set(this: Object, name: &std::ffi::CStr, value: Object) {
    if let Some(slot) = unsafe { field::<Object>(this, name) } {
        unsafe { ffi::sc_store_reference(this, slot, value) }
    }
}

fn get(this: Object, name: &std::ffi::CStr) -> Object {
    unsafe { field::<Object>(this, name).map_or(Object::NULL, |slot| *slot) }
}

extern "C" fn on_click(context: *mut c_void) {
    let loader = get(Object(context), LOADER);
    if !loader.is_null() && !unsafe { bsml::sc_songs_refreshing(loader) } {
        unsafe { bsml::sc_refresh_songs(loader) }
    }
}

extern "C" fn constructor(this: Object, loader: Object) {
    set(this, LOADER, loader);
    let button = unsafe {
        bsml::sc_menu_button_new(
            c"Refresh Songs".as_ptr(),
            c"Refresh your loaded songs".as_ptr(),
            on_click,
            this.0,
        )
    };
    set(this, BUTTON, button);
}

extern "C" fn initialize(this: Object) {
    unsafe { bsml::sc_menu_button_register(get(this, BUTTON), true) }
}

extern "C" fn dispose(this: Object) {
    unsafe { bsml::sc_menu_button_register(get(this, BUTTON), false) }
}
