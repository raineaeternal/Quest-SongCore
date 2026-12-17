//! Method hooks, installed with flamingo so they chain with other mods.

use std::ffi::{CStr, c_void};
use std::sync::atomic::{AtomicPtr, Ordering};

use crate::{ffi, log_error, log_info};

/// Holds a hook's trampoline to the original method.
pub struct Original(AtomicPtr<c_void>);

impl Original {
    pub const fn new() -> Self {
        Self(AtomicPtr::new(std::ptr::null_mut()))
    }

    /// # Safety
    /// `F` must be the hooked method's `extern "C"` signature, and the hook
    /// must be installed, which is true whenever the replacement is running.
    pub unsafe fn get<F: Copy>(&self) -> F {
        let pointer = self.0.load(Ordering::Acquire);
        debug_assert_eq!(size_of::<F>(), size_of::<*mut c_void>());
        unsafe { std::mem::transmute_copy(&pointer) }
    }

    fn slot(&self) -> *mut *mut c_void {
        self.0.as_ptr()
    }
}

impl Default for Original {
    fn default() -> Self {
        Self::new()
    }
}

/// Which method to replace.
pub struct Target {
    pub namespace: &'static CStr,
    pub class: &'static CStr,
    pub method: &'static CStr,
    pub argc: i32,
}

/// # Safety
/// `replacement` must be an `extern "C"` function with the target's signature.
pub unsafe fn install(
    name: &CStr,
    target: Target,
    replacement: *const c_void,
    original: &'static Original,
    final_hook: bool,
) {
    let method = crate::method(
        crate::class(target.namespace, target.class),
        target.method,
        target.argc,
    );
    let installed = unsafe {
        ffi::sc_hook(
            name.as_ptr(),
            method,
            replacement,
            original.slot(),
            final_hook,
        )
    };
    if installed {
        log_info(&format!("Installed Rust hook {name:?}"));
    } else {
        log_error(&format!("Failed to install Rust hook {name:?}"));
    }
}
