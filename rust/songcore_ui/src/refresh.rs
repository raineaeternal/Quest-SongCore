//! `RefreshSongButton.cpp`: a main menu button that refreshes the songs.

use std::ffi::c_void;
use std::sync::Mutex;

use songcore_core::songs;

use crate::ffi;
use crate::unity;

static BUTTON: Mutex<Option<unity::Safe>> = Mutex::new(None);

extern "C" fn clicked(_: *mut c_void) {
    if !songs::are_songs_refreshing() {
        songs::refresh(false, Box::new(|| {}));
    }
}

fn button() -> unity::Obj {
    let mut button = BUTTON.lock().expect("the refresh button lock is never poisoned");
    if button.is_none() {
        let made = unity::obj(unsafe {
            ffi::sc_menu_button_new(
                c"Refresh Songs".as_ptr(),
                c"Refresh your loaded songs".as_ptr(),
                clicked,
                std::ptr::null_mut(),
            )
        });
        *button = unity::safe(made);
    }
    unity::weak(&button)
}

pub fn initialize() {
    unsafe { ffi::sc_menu_button_register(unity::handle(button()), true) };
}

pub fn dispose() {
    let button = unity::weak(&BUTTON.lock().expect("the refresh button lock is never poisoned"));
    if !button.is_null() {
        unsafe { ffi::sc_menu_button_register(unity::handle(button), false) };
    }
}
