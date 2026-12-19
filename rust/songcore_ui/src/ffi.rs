//! The UI half of `cpp/include/songcore_bridge.h`.

use std::ffi::{c_char, c_void};

use songcore_il2cpp::Object;

unsafe extern "C" {
    pub fn sc_songs_refreshing(loader: Object) -> bool;
    pub fn sc_refresh_songs(loader: Object);
    pub fn sc_menu_button_new(
        text: *const c_char,
        hover_hint: *const c_char,
        on_click: extern "C" fn(*mut c_void),
        context: *mut c_void,
    ) -> Object;
    pub fn sc_menu_button_register(button: Object, registered: bool);
}
