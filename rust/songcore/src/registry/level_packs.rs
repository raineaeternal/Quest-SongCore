use std::sync::{Mutex, MutexGuard};

use log::warn;
use quest_hook::libil2cpp::{NonNullGc, SafePtr};

use crate::beatmap::LevelPack;
use crate::songs::SongLoader;

/// Static, because mods can add packs before the game starts, and they stay through a
/// soft restart.
pub static LEVEL_PACKS: LevelPackRegistry = LevelPackRegistry::new();

/// The level packs that mods added.
pub struct LevelPackRegistry {
    /// Shown in this order.
    packs: Mutex<Vec<SafePtr<LevelPack>>>,
}

impl LevelPackRegistry {
    const fn new() -> Self {
        Self { packs: Mutex::new(Vec::new()) }
    }

    fn packs(&self) -> MutexGuard<'_, Vec<SafePtr<LevelPack>>> {
        self.packs.lock().expect("the pack lock is never poisoned")
    }

    pub fn all(&self) -> Vec<SafePtr<LevelPack>> {
        self.packs().clone()
    }

    /// Shows `pack` until it is removed, also after a refresh or a soft restart.
    pub fn add(&self, pack: NonNullGc<LevelPack>) {
        let pack = SafePtr::new(pack);
        let mut packs = self.packs();
        if packs.contains(&pack) {
            warn!("A level pack was added more than once! not adding again");
            return;
        }
        packs.push(pack);
        drop(packs);
        update_shown();
    }

    pub fn remove(&self, pack: NonNullGc<LevelPack>) {
        let mut packs = self.packs();
        let Some(index) = packs.iter().position(|other| other.as_weak() == pack) else {
            warn!("A level pack was removed that is not there");
            return;
        };
        packs.remove(index);
        drop(packs);
        update_shown();
    }
}

/// Without a loader, the first refresh shows them.
fn update_shown() {
    if let Some(songs) = SongLoader::current() {
        songs.update_packs();
    }
}
