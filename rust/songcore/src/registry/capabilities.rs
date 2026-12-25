use std::fmt;
use std::sync::{Mutex, MutexGuard};

use log::warn;

use super::EventKind;
use crate::event::Event;

/// The name of a capability, as a mod wrote it. Two are equal if they only differ in
/// whitespace and case.
#[derive(Clone, Debug)]
pub struct Capability(String);

impl Capability {
    pub fn new(name: String) -> Self {
        Self(name)
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// Without whitespace, and in lowercase.
    pub fn normalized(&self) -> String {
        self.compared().collect()
    }

    fn compared(&self) -> impl Iterator<Item = char> {
        // C's `isspace` also counts the vertical tab.
        let is_space = |c: char| c.is_ascii_whitespace() || c == '\x0b';
        self.0.chars().filter(move |&c| !is_space(c)).map(|c| c.to_ascii_lowercase())
    }
}

impl PartialEq for Capability {
    fn eq(&self, other: &Self) -> bool {
        self.compared().eq(other.compared())
    }
}

impl Eq for Capability {}

impl fmt::Display for Capability {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(f)
    }
}

/// The capabilities that mods registered.
pub struct CapabilityRegistry {
    registered: Mutex<Vec<Capability>>,
    pub updated: Event<(Capability, EventKind)>,
}

/// Static, because mods register before the game starts, and stay registered through a
/// soft restart.
pub static CAPABILITIES: CapabilityRegistry = CapabilityRegistry::new();

impl CapabilityRegistry {
    const fn new() -> Self {
        Self { registered: Mutex::new(Vec::new()), updated: Event::new() }
    }

    fn registered(&self) -> MutexGuard<'_, Vec<Capability>> {
        self.registered.lock().expect("the capability lock is never poisoned")
    }

    pub fn all(&self) -> Vec<Capability> {
        self.registered().clone()
    }

    pub fn is_registered(&self, capability: &Capability) -> bool {
        self.registered().contains(capability)
    }

    pub fn register(&self, capability: Capability) {
        let mut registered = self.registered();
        if registered.contains(&capability) {
            warn!("Capability '{capability}' was registered more than once! not registering again");
            return;
        }
        registered.push(capability.clone());
        // The event may use the registry.
        drop(registered);
        self.updated.invoke(&(capability, EventKind::Registered));
    }

    pub fn unregister(&self, capability: Capability) {
        let mut registered = self.registered();
        let Some(index) = registered.iter().position(|other| *other == capability) else {
            warn!("Capability '{capability}' was unregistered more than once! not unregistering again");
            return;
        };
        registered.remove(index);
        drop(registered);
        self.updated.invoke(&(capability, EventKind::Unregistered));
    }
}
