//! The entry points `cpp/src/main.cpp` calls.

mod hooks;

// Keeps the hashing and audio C ABI in the static library.
pub use song_load_rs;

#[unsafe(no_mangle)]
pub extern "C" fn songcore_rs_install_hooks() {
    hooks::install();
}
