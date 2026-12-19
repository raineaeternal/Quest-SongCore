//! The parts of the public API that Rust owns. Rust code calls these directly.
//! C++ mods use `shared/SongCore.hpp`, which `cpp/src/Compat.cpp` forwards here.
//!
//! Text is bytes, because C++ mods may pass any.

/// What the game is capable of with the installed mods, for map requirements.
pub mod capabilities {
    use std::sync::Mutex;

    use crate::bridge::{log_warning, sc_capability_changed};

    static REGISTERED: Mutex<Vec<Vec<u8>>> = Mutex::new(Vec::new());

    /// Capabilities are compared without whitespace and case.
    fn sanitize(capability: &[u8]) -> Vec<u8> {
        capability
            .iter()
            // C's `isspace` also counts the vertical tab.
            .filter(|byte| !byte.is_ascii_whitespace() && **byte != b'\x0b')
            .map(u8::to_ascii_lowercase)
            .collect()
    }

    /// The caller must hold the lock on `REGISTERED`, so that C++ sees changes in order.
    /// C++ event handlers therefore cannot use this module, as was always the case.
    fn notify(capability: &[u8], sanitized: &[u8], registered: bool) {
        unsafe {
            sc_capability_changed(
                capability.as_ptr(),
                capability.len(),
                sanitized.as_ptr(),
                sanitized.len(),
                registered,
            );
        }
    }

    pub fn register(capability: &[u8]) {
        let mut registered = REGISTERED.lock().expect("the lock is never poisoned");
        let sanitized = sanitize(capability);
        if registered.contains(&sanitized) {
            log_warning(&format!(
                "Capability '{}' was registered more than once! not registering again",
                capability.escape_ascii()
            ));
            return;
        }
        registered.push(sanitized.clone());
        notify(capability, &sanitized, true);
    }

    pub fn unregister(capability: &[u8]) {
        let mut registered = REGISTERED.lock().expect("the lock is never poisoned");
        let sanitized = sanitize(capability);
        let Some(index) = registered.iter().position(|other| *other == sanitized) else {
            log_warning(&format!(
                "Capability '{}' was unregistered more than once! not unregistering again",
                capability.escape_ascii()
            ));
            return;
        };
        registered.remove(index);
        notify(capability, &sanitized, false);
    }

    pub fn is_registered(capability: &[u8]) -> bool {
        REGISTERED
            .lock()
            .expect("the lock is never poisoned")
            .contains(&sanitize(capability))
    }
}

/// Which mods keep the play button disabled.
pub mod play_button {
    use std::sync::Mutex;

    use crate::bridge::{CDisablingMod, log_warning, sc_play_button_changed};

    #[derive(Clone)]
    struct DisablingMod {
        id: Vec<u8>,
        reason: Vec<u8>,
    }

    static DISABLING: Mutex<Vec<DisablingMod>> = Mutex::new(Vec::new());

    /// Takes a copy, because event handlers may call this module again.
    fn notify(mods: Vec<DisablingMod>) {
        let mods: Vec<_> = mods
            .iter()
            .map(|disabling| CDisablingMod {
                mod_id: disabling.id.as_ptr(),
                mod_id_length: disabling.id.len(),
                reason: disabling.reason.as_ptr(),
                reason_length: disabling.reason.len(),
            })
            .collect();
        unsafe { sc_play_button_changed(mods.as_ptr(), mods.len()) };
    }

    pub fn disable(mod_id: &[u8], reason: &[u8]) {
        let mut disabling = DISABLING.lock().expect("the lock is never poisoned");
        if let Some(current) = disabling.iter().find(|other| other.id == mod_id) {
            log_warning(&format!(
                "Mod {} tried disabling the play button twice, which is not supported! current reason: {}, new reason: {}",
                mod_id.escape_ascii(),
                current.reason.escape_ascii(),
                reason.escape_ascii()
            ));
            return;
        }
        disabling.push(DisablingMod {
            id: mod_id.to_owned(),
            reason: reason.to_owned(),
        });
        let mods = disabling.clone();
        drop(disabling);
        notify(mods);
    }

    pub fn enable(mod_id: &[u8]) {
        let mut disabling = DISABLING.lock().expect("the lock is never poisoned");
        let Some(index) = disabling.iter().position(|other| other.id == mod_id) else {
            log_warning(&format!(
                "Mod {} tried enabling the play button twice, which is not supported!",
                mod_id.escape_ascii()
            ));
            return;
        };
        disabling.remove(index);
        let mods = disabling.clone();
        drop(disabling);
        notify(mods);
    }
}
