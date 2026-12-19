//! The entry points `cpp/src/main.cpp` calls.

mod hooks;

// Keeps the hashing and audio C ABI in the static library.
pub use song_load_rs;

use songcore_il2cpp::Object;

/// Call after the C++ types are registered, then run `AutoRegister` again.
#[unsafe(no_mangle)]
pub extern "C" fn songcore_rs_register_types() {
    songcore_ui::register_types();
}

#[unsafe(no_mangle)]
pub extern "C" fn songcore_rs_install_hooks() {
    hooks::install();
}

/// `System.Type` of the Rust `RefreshSongButton`, for Zenject.
#[unsafe(no_mangle)]
pub extern "C" fn songcore_rs_refresh_song_button_type() -> Object {
    songcore_ui::refresh_song_button::system_type()
}
