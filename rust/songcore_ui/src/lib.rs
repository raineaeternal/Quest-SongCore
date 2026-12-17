//! SongCore's UI: the classes BSML and Zenject bind to, and their logic.

mod ffi;
pub mod refresh_song_button;

/// Describes every UI class. The C++ types must already be registered.
pub fn register_types() {
    refresh_song_button::register();
}
