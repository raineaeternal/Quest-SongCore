//! Everything Rust knows about il2cpp. Android only: the symbols in [`ffi`]
//! come from `cpp/src/RustBridge.cpp` when the mod is linked.
//!
//! Objects are raw pointers into the game's heap. The garbage collector cannot
//! see Rust's heap, so store one only in a managed field or behind
//! quest_hook's `SafePtr`.

pub mod bsml;
pub mod class;
pub mod delegate;
pub mod ffi;
pub mod main_thread;
pub mod zenject;

use std::ffi::{CStr, c_void};

macro_rules! handle {
    ($(#[$doc:meta])* $name:ident) => {
        $(#[$doc])*
        #[repr(transparent)]
        #[derive(Clone, Copy)]
        pub struct $name(pub *mut c_void);

        impl $name {
            pub const NULL: Self = Self(std::ptr::null_mut());
            pub fn is_null(self) -> bool {
                self.0.is_null()
            }
        }
    };
}

handle!(/** `Il2CppObject*` */ Object);
handle!(/** `Il2CppClass*` */ Class);
handle!(/** `MethodInfo const*` */ Method);

/// il2cpp's `InvokerMethod`.
pub type Invoker = unsafe extern "C" fn(
    pointer: *const c_void,
    method: Method,
    object: Object,
    args: *mut *mut c_void,
    result: *mut c_void,
);

pub fn log_info(message: &str) {
    unsafe { ffi::sc_log(0, message.as_ptr(), message.len()) }
}

pub fn log_warn(message: &str) {
    unsafe { ffi::sc_log(1, message.as_ptr(), message.len()) }
}

pub fn log_error(message: &str) {
    unsafe { ffi::sc_log(2, message.as_ptr(), message.len()) }
}

pub fn class(namespace: &CStr, name: &CStr) -> Class {
    unsafe { ffi::sc_class(namespace.as_ptr(), name.as_ptr()) }
}

pub fn method(class: Class, name: &CStr, argc: i32) -> Method {
    unsafe { ffi::sc_method(class, name.as_ptr(), argc) }
}

/// Address of a named instance field, searching parent classes. Logs and
/// returns `None` for a missing field rather than writing somewhere wrong.
///
/// # Safety
/// `object` must be null or a live il2cpp object, and `T` must match the field.
pub unsafe fn field<T>(object: Object, name: &CStr) -> Option<*mut T> {
    if object.is_null() {
        return None;
    }
    let offset = unsafe { ffi::sc_field_offset(object, name.as_ptr()) };
    if offset < 0 {
        log_error(&format!("Missing field {name:?}"));
        return None;
    }
    Some(unsafe { object.0.cast::<u8>().add(offset as usize).cast() })
}

/// Invokes through `MethodInfo`. Returns `None` if the method is missing or threw.
///
/// # Safety
/// `args` must match the method's parameters: objects by pointer, value types
/// by pointer to the value.
pub unsafe fn invoke(method: Method, object: Object, args: &mut [*mut c_void]) -> Option<Object> {
    if method.is_null() {
        return None;
    }
    let mut result = Object::NULL;
    unsafe { ffi::sc_invoke(method, object, args.as_mut_ptr(), &mut result) }.then_some(result)
}

/// Reads a static reference field by name. Null if it is missing.
pub fn get_static_object(class: Class, name: &CStr) -> Object {
    unsafe { ffi::sc_static_field_object(class, name.as_ptr()) }
}

/// Reads a reference field by name. Null if the object or field is missing.
pub fn get_object(object: Object, name: &CStr) -> Object {
    // SAFETY: the field holds a reference, read as a pointer.
    unsafe { field::<Object>(object, name) }
        .map(|slot| unsafe { *slot })
        .unwrap_or(Object::NULL)
}

/// Writes a reference field by name, with the GC write barrier.
pub fn set_object(object: Object, name: &CStr, value: Object) {
    // SAFETY: the field holds a reference.
    if let Some(slot) = unsafe { field::<Object>(object, name) } {
        unsafe { ffi::sc_store_reference(object, slot, value) }
    }
}
