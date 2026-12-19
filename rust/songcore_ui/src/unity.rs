//! Calls into Unity by name. Each returns `None` or null instead of panicking
//! when something is missing.

use std::ffi::CStr;

use bs_cordl::UnityEngine::{Object as UnityObject, Vector2, Vector3};
use log::error;
use quest_hook::libil2cpp::{Arguments, Gc, Il2CppClass, Il2CppString, Returned, SafePtr};
use songcore_core::util::{self, Any};
use songcore_il2cpp::Object;

pub type Obj = Gc<Any>;
pub type Safe = SafePtr<Any>;

pub fn obj(handle: Object) -> Obj {
    Gc::new(handle.0.cast())
}

pub fn handle<T>(object: Gc<T>) -> Object {
    Object(object.get_pointer().cast_mut().cast())
}

pub fn safe(object: Obj) -> Option<Safe> {
    (!object.is_null()).then(|| SafePtr::new(object))
}

pub fn weak(object: &Option<Safe>) -> Obj {
    object.as_ref().map(SafePtr::as_weak).unwrap_or_default()
}

pub fn call<A, R, const N: usize>(target: Obj, name: &str, args: A) -> Option<R>
where
    A: Arguments<N>,
    R: Returned,
{
    util::call_on(target, name, args)
}

pub fn call_void<A, const N: usize>(target: Obj, name: &str, args: A)
where
    A: Arguments<N>,
{
    let _: Option<()> = util::call_on(target, name, args);
}

/// A reference field, by name.
pub fn get(object: Obj, field: &CStr) -> Obj {
    obj(songcore_il2cpp::get_object(handle(object), field))
}

pub fn set(object: Obj, field: &CStr, value: Obj) {
    songcore_il2cpp::set_object(handle(object), field, handle(value));
}

pub fn transform(component: Obj) -> Obj {
    call(component, "get_transform", ()).unwrap_or_default()
}

pub fn game_object(component: Obj) -> Obj {
    call(component, "get_gameObject", ()).unwrap_or_default()
}

pub fn set_active(game_object: Obj, active: bool) {
    call_void(game_object, "SetActive", (active,));
}

pub fn system_type(namespace: &CStr, name: &CStr) -> Obj {
    let class = songcore_il2cpp::class(namespace, name);
    if class.is_null() {
        return Gc::null();
    }
    obj(unsafe { songcore_il2cpp::ffi::sc_system_type(class) })
}

pub fn add_component(game_object: Obj, namespace: &CStr, name: &CStr) -> Obj {
    call(game_object, "AddComponent", (util::cast::<_, bs_cordl::System::Type>(system_type(namespace, name)),)).unwrap_or_default()
}

pub fn get_component(game_object: Obj, namespace: &CStr, name: &CStr) -> Obj {
    call(game_object, "GetComponent", (util::cast::<_, bs_cordl::System::Type>(system_type(namespace, name)),)).unwrap_or_default()
}

/// `UnityEngine.Object`'s implicit bool: false once destroyed.
pub fn alive(object: Obj) -> bool {
    !object.is_null()
        && UnityObject::op_Implicit(util::cast(object)).unwrap_or_else(|error| {
            error!("Object.op_Implicit threw: {error:?}");
            false
        })
}

pub fn destroy(object: Obj) {
    if alive(object)
        && let Err(error) = UnityObject::Destroy_Object1(util::cast(object))
    {
        error!("Object.Destroy threw: {error:?}");
    }
}

pub fn dont_destroy_on_load(object: Obj) {
    if let Err(error) = UnityObject::DontDestroyOnLoad(util::cast(object)) {
        error!("Object.DontDestroyOnLoad threw: {error:?}");
    }
}

pub fn new_game_object(name: &str) -> Obj {
    let Some(class) = quest_hook::libil2cpp::Il2CppClass::find("UnityEngine", "GameObject") else {
        return Gc::null();
    };
    let object = obj(unsafe { songcore_il2cpp::ffi::sc_object_new(songcore_il2cpp::Class(std::ptr::from_ref(class).cast_mut().cast())) });
    call_void(object, ".ctor", (util::string(name),));
    object
}

/// `new GameObject()`, named "New Game Object" by Unity.
pub fn new_unnamed_game_object() -> Obj {
    let class = songcore_il2cpp::class(c"UnityEngine", c"GameObject");
    if class.is_null() {
        return Gc::null();
    }
    let object = obj(unsafe { songcore_il2cpp::ffi::sc_object_new(class) });
    call_void(object, ".ctor", ());
    object
}

/// The delegate class an event's `add_` method takes.
pub fn handler_class(object: Obj, add: &str) -> songcore_il2cpp::Class {
    let Some(object) = object.as_ref() else {
        return songcore_il2cpp::Class::NULL;
    };
    AsRef::<quest_hook::libil2cpp::Il2CppObject>::as_ref(object)
        .class()
        .methods()
        .iter()
        .find(|method| method.name() == add && method.parameters().len() == 1)
        .map(|method| songcore_il2cpp::Class(std::ptr::from_ref(method.parameters()[0].ty().class()).cast_mut().cast()))
        .unwrap_or(songcore_il2cpp::Class::NULL)
}

pub fn set_text(text: Obj, value: &str) {
    call_void(text, "set_text", (util::string(value),));
}

pub fn string(value: &str) -> Gc<Il2CppString> {
    util::string(value)
}

pub fn position(transform: Obj) -> Option<[f32; 3]> {
    let position: Vector3 = call(transform, "get_position", ())?;
    Some([position.x, position.y, position.z])
}

pub fn set_position(transform: Obj, [x, y, z]: [f32; 3]) {
    call_void(transform, "set_position", (Vector3 { x, y, z },));
}

pub fn set_vector2(target: Obj, setter: &str, [x, y]: [f32; 2]) {
    call_void(target, setter, (Vector2 { x, y },));
}

/// `HMUI.ModalView.Hide(false, finished)`, past BSML's own `Hide()`.
pub fn hide_modal(mut modal: Obj, finished: Obj) {
    let Some(modal) = modal.as_mut() else {
        return;
    };
    let Some(hide) = Il2CppClass::find("HMUI", "ModalView")
        .and_then(|class| class.find_method::<(bool, Obj), (), (), 2>("Hide").ok())
    else {
        error!("Missing HMUI.ModalView.Hide");
        return;
    };
    // SAFETY: `HMUI.ModalView.Hide(bool, System.Action)` on a modal view.
    if let Err(error) = unsafe { hide.invoke_unchecked::<_, _, (), 2>(modal, (false, finished)) } {
        error!("Hide threw: {error:?}");
    }
}
