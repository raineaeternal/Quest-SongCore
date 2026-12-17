//! `include/songcore_bridge.h`. Keep the two in sync.

use std::ffi::{c_char, c_void};

use crate::{Class, Invoker, Method, Object};

#[repr(C)]
pub struct MethodDesc {
    pub name: *const c_char,
    pub pointer: *const c_void,
    pub invoker: Invoker,
    pub returns: Class,
    pub params: *const Class,
    pub param_count: usize,
    pub overrides: Method,
    pub constructor: bool,
}

#[repr(C)]
pub struct ClassDesc {
    pub namespaze: *const c_char,
    pub name: *const c_char,
    pub interfaces: *const Class,
    pub interface_count: usize,
    pub field_names: *const *const c_char,
    pub field_types: *const Class,
    pub field_count: usize,
    pub methods: *const MethodDesc,
    pub method_count: usize,
}

unsafe extern "C" {
    pub fn sc_log(level: i32, message: *const u8, length: usize);

    pub fn sc_class(namespaze: *const c_char, name: *const c_char) -> Class;
    pub fn sc_method(class: Class, name: *const c_char, argc: i32) -> Method;
    pub fn sc_virtual_method(object: Object, method: Method) -> Method;
    pub fn sc_field_offset(object: Object, name: *const c_char) -> i32;
    pub fn sc_is_instance(object: Object, class: Class) -> bool;
    pub fn sc_invoke(
        method: Method,
        object: Object,
        args: *mut *mut c_void,
        result: *mut Object,
    ) -> bool;
    pub fn sc_system_type(class: Class) -> Object;
    pub fn sc_store_reference(object: Object, field: *mut Object, value: Object);

    pub fn sc_hook(
        name: *const c_char,
        target: Method,
        replacement: *const c_void,
        original: *mut *mut c_void,
        final_hook: bool,
    ) -> bool;

    pub fn sc_register_class(desc: *const ClassDesc) -> *mut c_void;
    pub fn sc_registered_class(registration: *mut c_void) -> Class;

    pub fn sc_custom_level_pack_class() -> Class;
    pub fn sc_runtime_song_loader_class() -> Class;
    pub fn sc_note_spawn_lines(level_is_custom: *mut bool, show_lines: *mut bool);
}
