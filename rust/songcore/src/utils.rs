//! Helpers for il2cpp objects.

use anyhow::{Result, anyhow};
use log::error;
use quest_hook::libil2cpp::{
    Arguments, Gc, Il2CppArray, Il2CppClass, Il2CppException, Il2CppObject, Il2CppString,
    Il2CppType, Returned, Type, write_barrier,
};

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

/// A new managed string.
pub fn string(text: &str) -> Gc<Il2CppString> {
    Il2CppString::new(text)
}

/// A null string reads as empty, as `std::string(StringW)` does in C++.
pub fn read_or_empty(text: Gc<Il2CppString>) -> String {
    text.as_ref().map(Il2CppString::to_string_lossy).unwrap_or_default()
}

/// Stores a managed reference in a field of a live object, then tells the GC.
pub fn store<T>(slot: &mut T, value: T) {
    *slot = value;
    write_barrier(slot);
}

/// Any managed object as its `Il2CppObject` header, for calls by name.
pub fn object<T>(managed: &mut T) -> &mut Il2CppObject {
    // SAFETY: every il2cpp object starts with the header.
    unsafe { &mut *std::ptr::from_mut(managed).cast::<Il2CppObject>() }
}

/// Calls an instance method by name. `None` if it is missing or threw, where
/// quest-hook's own `invoke` would panic. `bs_cordl` has the typed methods;
/// these by-name calls are for the ones it cannot hold.
pub fn call<A, R, const N: usize>(target: &mut Il2CppObject, name: &str, args: A) -> Option<R>
where
    A: Arguments<N>,
    R: Returned,
{
    let method = match target.class().find_method::<A, (), R, N>(name) {
        Ok(method) => method,
        Err(error) => {
            error!("Missing method {}.{name}: {error:?}", target.class().name());
            return None;
        }
    };
    // SAFETY: the method was matched against `A` and `R`.
    match unsafe { method.invoke_unchecked(target, args) } {
        Ok(value) => Some(value),
        Err(error) => {
            error!("{name} threw: {error:?}");
            None
        }
    }
}

/// [`call`] on whatever object `target` points at.
pub fn call_on<T, A, R, const N: usize>(target: Gc<T>, name: &str, args: A) -> Option<R>
where
    A: Arguments<N>,
    R: Returned,
{
    let mut target = target;
    call(object(target.as_mut()?), name, args)
}

/// A pointer to any managed object as another managed type. Both name the
/// same il2cpp class; only Rust's view of it differs.
pub fn cast<T, U>(object: Gc<T>) -> Gc<U> {
    crate::types::reinterpret(object)
}

/// The elements of an array, or nothing for a null array.
pub fn elements<T: for<'a> Type<Held<'a> = T> + Copy>(array: Gc<Il2CppArray<T>>) -> Vec<T> {
    array
        .as_ref()
        .map(|array| array.as_slice().to_vec())
        .unwrap_or_default()
}

/// The elements of a `List`, truncated to its size, or nothing for null.
/// The game's lists hold enums, so callers name the mirror type over
/// `bs_cordl`'s, through [`crate::types::reinterpret`].
pub fn list_items<T>(list: Gc<bs_cordl::System::Collections::Generic::List_1<T>>) -> Vec<T>
where
    for<'a> T: Type<Held<'a> = T> + Copy,
{
    list.as_ref()
        .map(|list| {
            let mut items = elements(list._items);
            items.truncate(usize::try_from(list._size).unwrap_or(0));
            items
        })
        .unwrap_or_default()
}

/// Any managed object. quest-hook passes a `Gc<Il2CppObject>` only where a
/// parameter is `System.Object` itself; a `Gc<Any>` passes where it is any
/// reference type. The callee, as in C#, still sees the real class.
#[repr(transparent)]
pub struct Any(Il2CppObject);

// SAFETY: `Any` is an `Il2CppObject` header, matched only against non-byref
// reference types.
unsafe impl Type for Any {
    type Held<'a> = Option<&'a mut Self>;
    type HeldRaw = *mut Self;

    const NAMESPACE: &'static str = "System";
    const CLASS_NAME: &'static str = "Object";

    fn matches_reference_argument(ty: &Il2CppType) -> bool {
        !ty.is_ref() && !ty.class().is_value_type()
    }

    fn matches_value_argument(_: &Il2CppType) -> bool {
        false
    }

    fn matches_reference_parameter(ty: &Il2CppType) -> bool {
        !ty.is_ref() && !ty.class().is_value_type()
    }

    fn matches_value_parameter(_: &Il2CppType) -> bool {
        false
    }

    fn matches_return(ty: &Il2CppType) -> bool {
        !ty.is_ref() && !ty.class().is_value_type()
    }
}

impl AsRef<Il2CppObject> for Any {
    fn as_ref(&self) -> &Il2CppObject {
        &self.0
    }
}

impl AsMut<Il2CppObject> for Any {
    fn as_mut(&mut self) -> &mut Il2CppObject {
        &mut self.0
    }
}

/// `object` as an argument for any reference parameter.
pub fn any<T>(object: Gc<T>) -> Gc<Any> {
    cast(object)
}

/// Calls a static method by name. `None` if it is missing or threw.
pub fn call_static<A, R, const N: usize>(
    namespace: &str,
    class: &str,
    name: &str,
    args: A,
) -> Option<R>
where
    A: Arguments<N>,
    R: Returned,
{
    let Some(found) = Il2CppClass::find(namespace, class) else {
        error!("Missing class {namespace}.{class}");
        return None;
    };
    let method = match found.find_static_method::<A, (), R, N>(name) {
        Ok(method) => method,
        Err(error) => {
            error!("Missing method {namespace}.{class}.{name}: {error:?}");
            return None;
        }
    };
    // SAFETY: the method was matched against `A` and `R`.
    match unsafe { method.invoke_unchecked((), args) } {
        Ok(value) => Some(value),
        Err(error) => {
            error!("{name} threw: {error:?}");
            None
        }
    }
}
