use quest_hook::libil2cpp::{
    Arguments, Gc, Il2CppArray, Il2CppClass, Il2CppObject, Il2CppString, Il2CppType, Returned, write_barrier,
};

pub fn string(text: &str) -> Gc<Il2CppString> {
    Il2CppString::new(text)
}

/// `None` for a null string.
pub fn read(text: Gc<Il2CppString>) -> Option<String> {
    text.as_ref().map(Il2CppString::to_string_lossy)
}

/// A null string reads as empty, as `std::string(StringW)` does in C++.
pub fn read_or_empty(text: Gc<Il2CppString>) -> String {
    read(text).unwrap_or_default()
}

pub fn is_empty(text: Gc<Il2CppString>) -> bool {
    text.as_ref().is_none_or(|text| text.as_utf16().is_empty())
}

/// Stores a managed reference in a field of a live object, then tells the GC.
pub fn store<T>(slot: &mut T, value: T) {
    *slot = value;
    write_barrier(slot);
}

/// The elements of an array, or nothing for a null array.
pub fn elements<T: for<'a> quest_hook::libil2cpp::Type<Held<'a> = T> + Copy>(
    array: Gc<Il2CppArray<T>>,
) -> Vec<T> {
    array
        .as_ref()
        .map(|array| array.as_slice().to_vec())
        .unwrap_or_default()
}

pub fn strings(items: &[Gc<Il2CppString>]) -> Gc<Il2CppArray<Gc<Il2CppString>>> {
    Il2CppArray::new(items.iter().copied())
}

pub fn class(namespace: &str, name: &str) -> Option<&'static Il2CppClass> {
    Il2CppClass::find(namespace, name)
}

pub fn custom_level(level_id: &str) -> bool {
    level_id.starts_with(crate::CUSTOM_LEVEL_PREFIX)
}

pub fn custom_level_utf16(level_id: Gc<Il2CppString>) -> bool {
    const PREFIX: &[u16] = &[
        b'c' as u16, b'u' as u16, b's' as u16, b't' as u16, b'o' as u16, b'm' as u16,
        b'_' as u16, b'l' as u16, b'e' as u16, b'v' as u16, b'e' as u16, b'l' as u16,
        b'_' as u16,
    ];
    level_id
        .as_ref()
        .is_some_and(|id| id.as_utf16().starts_with(PREFIX))
}

/// `GetHashFromLevelID`.
pub fn hash_from_level_id(level_id: &str) -> &str {
    let Some(rest) = level_id.strip_prefix(crate::CUSTOM_LEVEL_PREFIX) else {
        return level_id;
    };
    rest.split(' ').next().unwrap_or(rest)
}

/// `lowerString`: ASCII only, as `tolower` in the C locale.
pub fn lower(text: &str) -> String {
    text.to_ascii_lowercase()
}

/// Any managed object as its `Il2CppObject` header, for calls by name.
pub fn object<T>(managed: &mut T) -> &mut Il2CppObject {
    // SAFETY: every il2cpp object starts with the header.
    unsafe { &mut *std::ptr::from_mut(managed).cast::<Il2CppObject>() }
}

/// Copies a plain value field, such as a `Color`, which bs_cordl does not
/// derive `Clone` for.
pub fn copy<T>(value: &T) -> T {
    // SAFETY: only used for structs of floats and integers.
    unsafe { std::ptr::read(value) }
}

/// Calls an instance method by name. `None` if it is missing or threw, where
/// quest-hook's own `invoke` would panic.
pub fn call<A, R, const N: usize>(target: &mut Il2CppObject, name: &str, args: A) -> Option<R>
where
    A: Arguments<N>,
    R: Returned,
{
    let method = match target.class().find_method::<A, (), R, N>(name) {
        Ok(method) => method,
        Err(error) => {
            songcore_il2cpp::log_error(&format!("Missing method {}.{name}: {error:?}", target.class().name()));
            return None;
        }
    };
    // SAFETY: the method was matched against `A` and `R`.
    match unsafe { method.invoke_unchecked(target, args) } {
        Ok(value) => Some(value),
        Err(error) => {
            songcore_il2cpp::log_error(&format!("{name} threw: {error:?}"));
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

/// Calls a static method by name. `None` if it is missing or threw.
pub fn call_static<A, R, const N: usize>(namespace: &str, class: &str, name: &str, args: A) -> Option<R>
where
    A: Arguments<N>,
    R: Returned,
{
    let Some(found) = Il2CppClass::find(namespace, class) else {
        songcore_il2cpp::log_error(&format!("Missing class {namespace}.{class}"));
        return None;
    };
    let method = match found.find_static_method::<A, (), R, N>(name) {
        Ok(method) => method,
        Err(error) => {
            songcore_il2cpp::log_error(&format!("Missing method {namespace}.{class}.{name}: {error:?}"));
            return None;
        }
    };
    // SAFETY: the method was matched against `A` and `R`.
    match unsafe { method.invoke_unchecked((), args) } {
        Ok(value) => Some(value),
        Err(error) => {
            songcore_il2cpp::log_error(&format!("{name} threw: {error:?}"));
            None
        }
    }
}

/// A pointer to any managed object as another managed type.
pub fn cast<T, U>(object: Gc<T>) -> Gc<U> {
    crate::types::reinterpret(object)
}

/// Any managed object. quest-hook passes a `Gc<Il2CppObject>` only where a
/// parameter is `System.Object` itself; a `Gc<Any>` passes where it is any
/// reference type. The callee, as in C#, still sees the real class.
#[repr(transparent)]
pub struct Any(Il2CppObject);

// SAFETY: `Any` is an `Il2CppObject` header, matched only against non-byref
// reference types.
unsafe impl quest_hook::libil2cpp::Type for Any {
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
