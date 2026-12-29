//! The Rust core of the mod. `songcore_ui` is the cdylib around it, which
//! compiles the C++ in `cpp` and exports the C ABI, declared by the headers
//! in `shared`, and the modloader's entry points.
//!
//! The modules are `pub` for that crate: it owns the C ABI, the C++ bridge
//! names and the startup, while this one owns the state and the game.

/// Stores a reference in a field of a game object, and tells the garbage collector. Otherwise it
/// could free what was stored, if nothing else refers to it.
///
/// ```ignore
/// set_field!(pack._beatmapLevels = levels.as_gc());
/// ```
macro_rules! set_field {
    ($object:ident $(.$field:ident)+ = $value:expr) => {{
        $object$(.$field)+ = $value;
        ::quest_hook::libil2cpp::write_barrier(&mut $object$(.$field)+);
    }};
}

pub mod assets;
pub mod beatmap;
pub mod bridge;
pub mod characteristics;
pub mod config;
pub mod event;
pub mod hooks;
pub mod icons;
pub mod level_select;
pub mod logging;
pub mod overrides;
pub mod play_buttons;
pub mod registry;
pub mod runtime;
pub mod services;
pub mod song_list;
pub mod songs;
pub mod types;
pub mod utils;
mod zenject;

use std::os::unix::ffi::OsStrExt;
use std::path::Path;

/// What the game and the C++ name levels with.
pub const CUSTOM_LEVEL_PREFIX: &str = "custom_level_";

/// As [`CUSTOM_LEVEL_PREFIX`], for level packs.
pub const CUSTOM_PACK_PREFIX: &str = "custom_levelPack_";

/// What `LevelSelect.cpp` used to hand the events, and what the C ABI hands
/// mods: a UTF-8 text and its length. Read it before the callback returns.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Str {
    data: *const u8,
    len: usize,
}

impl Str {
    pub const EMPTY: Self = Self {
        data: std::ptr::null(),
        len: 0,
    };

    pub fn new(text: &[u8]) -> Self {
        Self {
            data: text.as_ptr(),
            len: text.len(),
        }
    }

    pub fn of(text: &str) -> Self {
        Self::new(text.as_bytes())
    }

    /// Paths are bytes, which may not be UTF-8, as on Linux.
    pub fn path(path: &Path) -> Self {
        Self::new(path.as_os_str().as_bytes())
    }

    /// # Safety
    /// `data` is null or `len` bytes that live for `'a`.
    pub unsafe fn read<'a>(&self) -> &'a [u8] {
        if self.data.is_null() || self.len == 0 {
            return &[];
        }
        // SAFETY: the caller vouches for the bytes.
        unsafe { std::slice::from_raw_parts(self.data, self.len) }
    }

    /// Replaces what is not UTF-8.
    ///
    /// # Safety
    /// As [`Self::read`].
    pub unsafe fn read_string(&self) -> String {
        // SAFETY: the caller vouches for the bytes.
        String::from_utf8_lossy(unsafe { self.read() }).into_owned()
    }
}
