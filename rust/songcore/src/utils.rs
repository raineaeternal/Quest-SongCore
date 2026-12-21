//! Helpers for il2cpp objects.

use anyhow::{Result, anyhow};
use quest_hook::libil2cpp::{Gc, Il2CppArray, Il2CppException, Il2CppString, Type};

pub type Strings = Gc<Il2CppArray<Gc<Il2CppString>>>;

/// Trait alias for what a class needs to be a generic method's argument.
pub trait Class: for<'a> Type<Held<'a> = Option<&'a mut Self>> + Sized + 'static {}
impl<T: for<'a> Type<Held<'a> = Option<&'a mut T>> + 'static> Class for T {}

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
