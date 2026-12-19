//! Custom il2cpp classes. Rust describes them and `custom-types` builds them.

use std::ffi::{CStr, c_char, c_void};

use crate::{Class, Invoker, Method, Object, ffi};

/// An instance method.
pub struct MethodSpec<'a> {
    pub name: &'a CStr,
    pub pointer: *const c_void,
    pub invoker: Invoker,
    /// Null for `void`.
    pub returns: Class,
    pub params: &'a [Class],
    /// The interface method this implements, or null.
    pub overrides: Method,
    pub constructor: bool,
}

impl<'a> MethodSpec<'a> {
    /// A `void` method that implements nothing.
    pub fn new(name: &'a CStr, pointer: *const c_void, invoker: Invoker, params: &'a [Class]) -> Self {
        Self {
            name,
            pointer,
            invoker,
            returns: Class::NULL,
            params,
            overrides: Method::NULL,
            constructor: false,
        }
    }
}

/// A class deriving from `System.Object` whose fields are all references.
pub struct ClassSpec<'a> {
    pub namespace: &'a CStr,
    pub name: &'a CStr,
    pub interfaces: &'a [Class],
    pub fields: &'a [(&'a CStr, Class)],
    pub methods: &'a [MethodSpec<'a>],
}

/// A registered class. Its `Il2CppClass` exists after
/// `custom_types::Register::AutoRegister`.
#[derive(Clone, Copy)]
pub struct Registration(*mut c_void);

// The pointer is only ever handed back to the bridge.
unsafe impl Send for Registration {}
unsafe impl Sync for Registration {}

impl Registration {
    pub fn class(self) -> Class {
        unsafe { ffi::sc_registered_class(self.0) }
    }

    /// A new instance, with every field null. No constructor runs.
    pub fn instantiate(self) -> Object {
        unsafe { ffi::sc_object_new(self.class()) }
    }
}

/// # Safety
/// Each method's `pointer` and `invoker` must agree with its `params` and
/// `returns`.
pub unsafe fn register(spec: &ClassSpec) -> Registration {
    unsafe { describe(spec, ffi::sc_register_class) }
}

/// Registers at once rather than at `custom_types::Register::AutoRegister`,
/// so fields may have the types of classes that registered there.
///
/// # Safety
/// As for [`register`].
pub unsafe fn register_now(spec: &ClassSpec) -> Registration {
    unsafe { describe(spec, ffi::sc_register_class_now) }
}

unsafe fn describe(
    spec: &ClassSpec,
    submit: unsafe extern "C" fn(*const ffi::ClassDesc) -> *mut c_void,
) -> Registration {
    let void = crate::class(c"System", c"Void");
    let field_names: Vec<*const c_char> = spec.fields.iter().map(|f| f.0.as_ptr()).collect();
    let field_types: Vec<Class> = spec.fields.iter().map(|f| f.1).collect();
    let methods: Vec<ffi::MethodDesc> = spec
        .methods
        .iter()
        .map(|m| ffi::MethodDesc {
            name: m.name.as_ptr(),
            pointer: m.pointer,
            invoker: m.invoker,
            returns: if m.returns.is_null() { void } else { m.returns },
            params: m.params.as_ptr(),
            param_count: m.params.len(),
            overrides: m.overrides,
            constructor: m.constructor,
        })
        .collect();

    let desc = ffi::ClassDesc {
        namespaze: spec.namespace.as_ptr(),
        name: spec.name.as_ptr(),
        interfaces: spec.interfaces.as_ptr(),
        interface_count: spec.interfaces.len(),
        field_names: field_names.as_ptr(),
        field_types: field_types.as_ptr(),
        field_count: field_types.len(),
        methods: methods.as_ptr(),
        method_count: methods.len(),
    };
    // The bridge copies the description before returning.
    Registration(unsafe { submit(&desc) })
}

// Invokers unpack il2cpp's boxed call: reference arguments arrive as the
// object pointer itself, value arguments as a pointer to the value, and the
// return value is written through `result`.

/// Invoker for `void f(this)`.
///
/// # Safety
/// Called by il2cpp with a matching method pointer.
pub unsafe extern "C" fn invoke_void(
    pointer: *const c_void,
    _: Method,
    object: Object,
    _: *mut *mut c_void,
    _: *mut c_void,
) {
    unsafe {
        let function: extern "C" fn(Object) = std::mem::transmute(pointer);
        function(object);
    }
}

/// Invoker for `void f(this, ReferenceType)`.
///
/// # Safety
/// Called by il2cpp with a matching method pointer and one argument.
pub unsafe extern "C" fn invoke_void_object(
    pointer: *const c_void,
    _: Method,
    object: Object,
    args: *mut *mut c_void,
    _: *mut c_void,
) {
    unsafe {
        let function: extern "C" fn(Object, Object) = std::mem::transmute(pointer);
        function(object, Object(*args));
    }
}

/// Invoker for `void f(this, ReferenceType, int)`.
///
/// # Safety
/// Called by il2cpp with a matching method pointer and two arguments.
pub unsafe extern "C" fn invoke_void_object_int(
    pointer: *const c_void,
    _: Method,
    object: Object,
    args: *mut *mut c_void,
    _: *mut c_void,
) {
    unsafe {
        let function: extern "C" fn(Object, Object, i32) = std::mem::transmute(pointer);
        function(object, Object(*args), *(*args.add(1)).cast::<i32>());
    }
}

/// Invoker for `void f(this, bool)`.
///
/// # Safety
/// Called by il2cpp with a matching method pointer and one argument.
pub unsafe extern "C" fn invoke_void_bool(
    pointer: *const c_void,
    _: Method,
    object: Object,
    args: *mut *mut c_void,
    _: *mut c_void,
) {
    unsafe {
        let function: extern "C" fn(Object, bool) = std::mem::transmute(pointer);
        function(object, *(*args).cast::<bool>());
    }
}

/// Invoker for `bool f(this)`.
///
/// # Safety
/// Called by il2cpp with a matching method pointer and room for a `bool`.
pub unsafe extern "C" fn invoke_bool(
    pointer: *const c_void,
    _: Method,
    object: Object,
    _: *mut *mut c_void,
    result: *mut c_void,
) {
    unsafe {
        let function: extern "C" fn(Object) -> bool = std::mem::transmute(pointer);
        *result.cast::<bool>() = function(object);
    }
}

/// Invoker for `ReferenceType f(this)`.
///
/// # Safety
/// Called by il2cpp with a matching method pointer and room for a pointer.
pub unsafe extern "C" fn invoke_object(
    pointer: *const c_void,
    _: Method,
    object: Object,
    _: *mut *mut c_void,
    result: *mut c_void,
) {
    unsafe {
        let function: extern "C" fn(Object) -> Object = std::mem::transmute(pointer);
        *result.cast::<Object>() = function(object);
    }
}
