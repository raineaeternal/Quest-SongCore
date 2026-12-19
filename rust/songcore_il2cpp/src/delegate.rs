//! `custom_types::MakeDelegate` for the argument shapes SongCore needs. Each
//! delegate calls a plain function, which travels as the context pointer.

use std::ffi::c_void;

use crate::{Class, Object, ffi};

const VOID: i32 = 0;
const OBJECT: i32 = 1;
const OBJECT_INT: i32 = 2;
const INT_FLOAT: i32 = 3;

extern "C" fn call_void(context: *mut c_void, _: *mut *mut c_void) {
    // SAFETY: `action` passes a `fn()` as the context.
    let function: fn() = unsafe { std::mem::transmute(context) };
    function();
}

extern "C" fn call_object(context: *mut c_void, args: *mut *mut c_void) {
    // SAFETY: `object` passes a `fn(Object)`, and the bridge passes one
    // pointer to an object pointer.
    unsafe {
        let function: fn(Object) = std::mem::transmute(context);
        function(*(*args).cast::<Object>());
    }
}

extern "C" fn call_object_int(context: *mut c_void, args: *mut *mut c_void) {
    // SAFETY: as in `call_object`, with a second pointer to an `int`.
    unsafe {
        let function: fn(Object, i32) = std::mem::transmute(context);
        function(*(*args).cast::<Object>(), *(*args.add(1)).cast::<i32>());
    }
}

extern "C" fn call_int_float(context: *mut c_void, args: *mut *mut c_void) {
    // SAFETY: the bridge passes pointers to an `int` and a `float`.
    unsafe {
        let function: fn(i32, f32) = std::mem::transmute(context);
        function(*(*args).cast::<i32>(), *(*args.add(1)).cast::<f32>());
    }
}

/// A `System.Action`.
pub fn action(function: fn()) -> Object {
    let class = crate::class(c"System", c"Action");
    unsafe { ffi::sc_delegate_new(class, VOID, call_void, function as *mut c_void) }
}

/// A delegate of `class` taking one reference argument.
pub fn object(class: Class, function: fn(Object)) -> Object {
    unsafe { ffi::sc_delegate_new(class, OBJECT, call_object, function as *mut c_void) }
}

/// A delegate of `class` taking a reference and an `int` sized enum.
pub fn object_int(class: Class, function: fn(Object, i32)) -> Object {
    unsafe { ffi::sc_delegate_new(class, OBJECT_INT, call_object_int, function as *mut c_void) }
}

/// A delegate of `class` taking an `int` sized enum and a `float`.
pub fn int_float(class: Class, function: fn(i32, f32)) -> Object {
    unsafe { ffi::sc_delegate_new(class, INT_FLOAT, call_int_float, function as *mut c_void) }
}
