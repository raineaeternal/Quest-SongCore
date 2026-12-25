//! Helpers for il2cpp objects.

use anyhow::{Result, anyhow};
use bs_cordl::UnityEngine::Color;
use quest_hook::libil2cpp::{Gc, Il2CppException};

/// The game's color.
pub fn color(color: song_load_rs::color::Color) -> Color {
    let song_load_rs::color::Color { r, g, b, a } = color;
    Color { r, g, b, a }
}

/// Use this before `?` on every il2cpp call. `?` alone compiles too, but `anyhow`
/// would keep the exception on Rust's heap, where the GC does not see it and may
/// free it before it is logged.
pub trait ExceptionText<T> {
    fn exception_text(self) -> Result<T>;
}

impl<T> ExceptionText<T> for Result<T, Gc<Il2CppException>> {
    fn exception_text(self) -> Result<T> {
        self.map_err(|exception| anyhow!("{exception}"))
    }
}
