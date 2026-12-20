//! The mod, `libsongcore.so`. `build.rs` compiles the C++ part.
//!
//! The public API is the C ABI in `api`, declared by the headers in `shared`.

mod api;
mod assets;
mod bridge;
mod characteristics;
mod config;
mod event;
mod ffi;
mod hooks;
mod level_select;
mod loader;
mod logging;
mod main_thread;
mod overrides;
mod registry;
mod services;
mod songs;
mod startup;
mod types;
mod utils;
mod zenject;

use std::os::unix::ffi::OsStrExt;
use std::path::Path;

use quest_hook::libil2cpp::{Gc, Il2CppObject};

/// A managed object across the bridge, where `bs_cordl` has no type for it.
pub type Object = Gc<Il2CppObject>;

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
}

/// What the game and the C++ name levels with.
pub const CUSTOM_LEVEL_PREFIX: &str = "custom_level_";
