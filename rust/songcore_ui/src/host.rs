//! Classes BSML parses into. Each has the fields its BSML names by `id` and
//! the methods it names in `on-click` and similar. They are registered on
//! first use, once BSML's own classes exist.

use std::ffi::{CStr, c_void};
use std::sync::OnceLock;

use songcore_il2cpp::class::{ClassSpec, MethodSpec, Registration};
use songcore_il2cpp::{Class, Invoker, Object, class};

#[derive(Clone, Copy)]
pub enum TypeRef {
    Void,
    /// A namespace and a name.
    Named(&'static CStr, &'static CStr),
    /// A class found at registration, such as a generic instance.
    Resolve(fn() -> Class),
}

impl TypeRef {
    fn class(self) -> Class {
        match self {
            Self::Void => Class::NULL,
            Self::Named(namespace, name) => class(namespace, name),
            Self::Resolve(resolve) => resolve(),
        }
    }
}

pub const VOID: TypeRef = TypeRef::Void;
pub const BOOLEAN: TypeRef = TypeRef::Named(c"System", c"Boolean");
pub const INT32: TypeRef = TypeRef::Named(c"System", c"Int32");

pub struct HostSpec {
    pub name: &'static CStr,
    pub fields: &'static [(&'static CStr, TypeRef)],
    pub methods: &'static [HostMethod],
}

pub struct HostMethod {
    pub name: &'static CStr,
    pub pointer: *const c_void,
    pub invoker: Invoker,
    pub params: &'static [TypeRef],
    pub returns: TypeRef,
}

// Only read to build the description.
unsafe impl Sync for HostMethod {}

/// Registers `spec` once and returns a new instance with null fields.
pub fn instantiate(spec: &HostSpec, registration: &OnceLock<Option<Registration>>) -> Object {
    let registration = registration.get_or_init(|| {
        let fields: Vec<(&CStr, Class)> = spec.fields.iter().map(|(name, ty)| (*name, ty.class())).collect();
        let params: Vec<Vec<Class>> = spec
            .methods
            .iter()
            .map(|method| method.params.iter().map(|ty| ty.class()).collect())
            .collect();
        let returns: Vec<Class> = spec.methods.iter().map(|method| method.returns.class()).collect();
        let missing = fields.iter().any(|(_, class)| class.is_null())
            || params.iter().flatten().any(|class| class.is_null())
            || spec
                .methods
                .iter()
                .zip(&returns)
                .any(|(method, class)| !matches!(method.returns, TypeRef::Void) && class.is_null());
        if missing {
            songcore_il2cpp::log_error(&format!("A type {:?} uses is missing", spec.name));
            return None;
        }
        let methods: Vec<MethodSpec> = spec
            .methods
            .iter()
            .zip(&params)
            .zip(&returns)
            .map(|((method, params), returns)| {
                let mut described = MethodSpec::new(method.name, method.pointer, method.invoker, params);
                described.returns = *returns;
                described
            })
            .collect();
        let class_spec = ClassSpec {
            namespace: c"SongCore.UI",
            name: spec.name,
            interfaces: &[],
            fields: &fields,
            methods: &methods,
        };
        // SAFETY: each pointer and invoker matches its parameters and return.
        Some(unsafe { songcore_il2cpp::class::register_now(&class_spec) })
    });
    registration.map(Registration::instantiate).unwrap_or(Object::NULL)
}
