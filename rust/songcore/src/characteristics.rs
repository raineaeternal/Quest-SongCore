//! `Characteristics.cpp`: the game's characteristics plus registered ones.
//!
//! This keeps the two lists and keeps the game's collection in step, while
//! `registry` owns what mods register, which outlives a run of the game.

use std::sync::{Arc, Mutex, MutexGuard, Weak};

use bs_cordl::GlobalNamespace::{AppStaticSettingsSO, BeatmapCharacteristicCollection};
use log::error;
use quest_hook::libil2cpp::{Il2CppString, NonNullGc, SafePtr};

use crate::registry::EventKind;
use crate::registry::characteristics::{CHARACTERISTICS, CharacteristicInfo};
use crate::types::Characteristic;

/// The characteristics of one run of the game, which has its own collection.
pub struct Characteristics {
    collection: SafePtr<BeatmapCharacteristicCollection>,
    enable_360_degree_levels: bool,
    lists: Mutex<Lists>,
    /// To `updated` of [`CHARACTERISTICS`].
    subscription: u64,
}

impl Characteristics {
    /// Adds what is registered already, and follows the registry from then on.
    pub fn new(
        mut collection: NonNullGc<BeatmapCharacteristicCollection>,
        settings: NonNullGc<AppStaticSettingsSO>,
    ) -> Arc<Self> {
        // The game's own, also those that it disables.
        let enabled = (0..)
            .map_while(|value| Characteristic(value).declared())
            .map(|characteristic| {
                let icon = collection
                    .GetBeatmapCharacteristicIcon(characteristic)
                    .unwrap_or_default();
                CharacteristicInfo::from_game(characteristic, icon)
            })
            .collect();
        let this = Arc::new_cyclic(|this: &Weak<Self>| {
            let this = this.clone();
            let subscription = CHARACTERISTICS.updated.subscribe(move |(info, kind)| {
                let Some(this) = this.upgrade() else {
                    return;
                };
                match kind {
                    EventKind::Registered => this.add(info.clone()),
                    EventKind::Unregistered => this.remove(info),
                }
            });
            Characteristics {
                collection: SafePtr::new(collection),
                enable_360_degree_levels: settings.enable360DegreeLevels,
                lists: Mutex::new(Lists { enabled, disabled: Vec::new() }),
                subscription,
            }
        });
        for info in CHARACTERISTICS.all() {
            this.add(info);
        }
        this
    }

    fn lists(&self) -> MutexGuard<'_, Lists> {
        self.lists
            .lock()
            .expect("the characteristics lock is never poisoned")
    }

    fn add(&self, info: CharacteristicInfo) {
        let mut lists = self.lists();
        let name = &info.serialized_name;
        let has = |list: &[CharacteristicInfo]| list.iter().any(|other| other.serialized_name == *name);
        if info.requires_360_movement && !self.enable_360_degree_levels {
            if !has(&lists.disabled) {
                lists.disabled.push(info);
            }
            return;
        }
        if has(&lists.enabled) {
            return;
        }
        // A characteristic with its own SO must also be found by serialized name.
        let so = info.so();
        let mut collection = self.collection.as_weak();
        if !so.is_null()
            && let Some(map) = collection._beatmapCharacteristicsBySerializedName.as_mut()
            && let Err(error) = map.Add(Il2CppString::new(name), so)
        {
            error!("Failed to add characteristic {name} to the collection: {error:?}");
        }
        lists.enabled.push(info);
    }

    fn remove(&self, info: &CharacteristicInfo) {
        let mut lists = self.lists();
        let name = &info.serialized_name;
        lists.disabled.retain(|other| other.serialized_name != *name);
        let Some(index) = lists
            .enabled
            .iter()
            .position(|other| other.serialized_name == *name)
        else {
            return;
        };
        let removed = lists.enabled.remove(index);
        // The dictionary only carries characteristics that brought their SO.
        let mut collection = self.collection.as_weak();
        if removed.characteristic_so.is_some()
            && let Some(map) = collection._beatmapCharacteristicsBySerializedName.as_mut()
            && let Err(error) = map.Remove_TKey0(Il2CppString::new(name))
        {
            error!("Failed to remove characteristic {name} from the collection: {error:?}");
        }
    }

    fn find(&self, predicate: impl Fn(&CharacteristicInfo) -> bool) -> Option<CharacteristicInfo> {
        let lists = self.lists();
        lists
            .enabled
            .iter()
            .chain(&lists.disabled)
            .find(|info| predicate(info))
            .cloned()
    }

    /// Also those that are disabled.
    pub fn all(&self) -> Vec<CharacteristicInfo> {
        let lists = self.lists();
        lists.enabled.iter().chain(&lists.disabled).cloned().collect()
    }

    pub fn by_serialized_name(&self, serialized_name: &str) -> Option<CharacteristicInfo> {
        self.find(|info| info.serialized_name == serialized_name)
    }

    pub fn by_characteristic(&self, characteristic: Characteristic) -> Option<CharacteristicInfo> {
        self.find(|info| info.sorting_order == characteristic.0)
    }
}

impl Drop for Characteristics {
    fn drop(&mut self) {
        CHARACTERISTICS.updated.unsubscribe(self.subscription);
    }
}

struct Lists {
    enabled: Vec<CharacteristicInfo>,
    disabled: Vec<CharacteristicInfo>,
}
