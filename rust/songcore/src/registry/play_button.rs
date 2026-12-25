use std::sync::{Mutex, MutexGuard};

use log::warn;

use crate::event::Event;

/// Static, because mods can disable the button before the game starts, and it stays
/// disabled through a soft restart.
pub static PLAY_BUTTON: PlayButtonRegistry = PlayButtonRegistry::new();

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DisablingMod {
    pub id: String,
    pub reason: String,
}

/// The mods that keep the play button disabled.
pub struct PlayButtonRegistry {
    disabling: Mutex<Vec<DisablingMod>>,
    /// Has all that disable it now.
    pub changed: Event<Vec<DisablingMod>>,
}

impl PlayButtonRegistry {
    const fn new() -> Self {
        Self { disabling: Mutex::new(Vec::new()), changed: Event::new() }
    }

    fn disabling(&self) -> MutexGuard<'_, Vec<DisablingMod>> {
        self.disabling.lock().expect("the play button lock is never poisoned")
    }

    pub fn disabling_mods(&self) -> Vec<DisablingMod> {
        self.disabling().clone()
    }

    pub fn disable(&self, id: String, reason: String) {
        let mut disabling = self.disabling();
        if let Some(current) = disabling.iter().find(|other| other.id == id) {
            warn!(
                "Mod {id} tried disabling the play button twice, which is not supported! current reason: {}, new reason: {reason}",
                current.reason
            );
            return;
        }
        disabling.push(DisablingMod { id, reason });
        let mods = disabling.clone();
        // The event may use the registry.
        drop(disabling);
        self.changed.invoke(&mods);
    }

    pub fn enable(&self, id: &str) {
        let mut disabling = self.disabling();
        let Some(index) = disabling.iter().position(|other| other.id == id) else {
            warn!("Mod {id} tried enabling the play button twice, which is not supported!");
            return;
        };
        disabling.remove(index);
        let mods = disabling.clone();
        drop(disabling);
        self.changed.invoke(&mods);
    }
}
