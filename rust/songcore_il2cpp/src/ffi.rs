//! `cpp/include/songcore_bridge.h`. Keep the two in sync.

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
    /// Starts il2cpp's function table, custom-types and BSML. Call once, from
    /// `late_load`, before anything else here.
    pub fn sc_install();

    pub fn sc_class(namespaze: *const c_char, name: *const c_char) -> Class;
    pub fn sc_method(class: Class, name: *const c_char, argc: i32) -> Method;
    pub fn sc_field_offset(object: Object, name: *const c_char) -> i32;
    pub fn sc_static_field_object(class: Class, name: *const c_char) -> Object;
    pub fn sc_is_instance(object: Object, class: Class) -> bool;
    pub fn sc_invoke(
        method: Method,
        object: Object,
        args: *mut *mut c_void,
        result: *mut Object,
    ) -> bool;
    pub fn sc_system_type(class: Class) -> Object;
    pub fn sc_store_reference(object: Object, field: *mut Object, value: Object);

    pub fn sc_register_class(desc: *const ClassDesc) -> *mut c_void;
    pub fn sc_registered_class(registration: *mut c_void) -> Class;
    pub fn sc_register_class_now(desc: *const ClassDesc) -> *mut c_void;
    pub fn sc_object_new(class: Class) -> Object;

    pub fn sc_zenject_install(
        location: i32,
        install: extern "C" fn(context: *mut c_void, container: Object),
        context: *mut c_void,
    );
    pub fn sc_zenject_bind(container: Object, class: Class);
    pub fn sc_zenject_bind_instance(container: Object, class: Class, instance: Object);
    pub fn sc_zenject_try_resolve(container: Object, class: Class) -> Object;

    pub fn sc_main_thread_schedule(run: extern "C" fn(*mut c_void), context: *mut c_void);
    pub fn sc_main_thread_schedule_until(
        until: extern "C" fn(*mut c_void) -> bool,
        run: extern "C" fn(*mut c_void),
        context: *mut c_void,
    );
    pub fn sc_bsml_parse(text: *const u8, length: usize, parent: Object, host: Object) -> bool;
    pub fn sc_bsml_cell_new() -> Object;
    pub fn sc_sprite_load_raw(data: *const u8, length: usize) -> Object;
    pub fn sc_sprite_from_array(data: *const u8, length: usize) -> Object;
    pub fn sc_text_create(
        parent: Object,
        text: *const u8,
        length: usize,
        font_size: f32,
        x: f32,
        y: f32,
    ) -> Object;
    pub fn sc_gradient_parse(text: *const u8, length: usize) -> *mut c_void;
    pub fn sc_gradient_sample(gradient: *mut c_void, time: f32, out: *mut u8);
    pub fn sc_parse_html_color(text: *const u8, length: usize, out: *mut f32) -> bool;
    pub fn sc_modal_set_on_hide(
        modal: Object,
        run: Option<extern "C" fn(*mut c_void)>,
        context: *mut c_void,
    );
    pub fn sc_button_icon_set(button_icon_image: Object, sprite: Object);

    pub fn sc_delegate_new(
        class: Class,
        shape: i32,
        run: extern "C" fn(context: *mut c_void, args: *mut *mut c_void),
        context: *mut c_void,
    ) -> Object;
}
