//! `Characteristics.cpp`: the game's characteristics plus registered ones.
//!
//! The C++ class is gone; this keeps its two lists and keeps the game's
//! collection in step, while `registry` owns what mods register. Level loading
//! and the hooks read the lists here instead of calling `sc_characteristic`.

use log::{error, warn};
use std::sync::Mutex;

use bs_cordl::GlobalNamespace::{
    AppStaticSettingsSO, BeatmapCharacteristic, BeatmapCharacteristicCollection,
};
use bs_cordl::System::Collections::Generic::{IReadOnlyList_1, List_1};

use crate::event::Event;
use crate::registry::{self, CharacteristicInfo, EventKind};
use crate::types::Characteristic;
use quest_hook::libil2cpp::{Gc, Il2CppString, NonNullGc, SafePtr};

struct Service {
    collection: SafePtr<BeatmapCharacteristicCollection>,
    enable_360_degree_levels: bool,
    enabled: Vec<CharacteristicInfo>,
    disabled: Vec<CharacteristicInfo>,
    subscription: u64,
}

static SERVICE: Mutex<Option<Service>> = Mutex::new(None);

/// The service's own `CharacteristicsUpdated`, invoked after its lists change.
pub static UPDATED: Event<(CharacteristicInfo, EventKind)> = Event::new();

fn game_list(
    mut collection: NonNullGc<BeatmapCharacteristicCollection>,
    list: Gc<IReadOnlyList_1<BeatmapCharacteristic>>,
    what: &str,
) -> Vec<CharacteristicInfo> {
    // The same C# list, with the enum as a plain integer.
    let list = match list.cast::<List_1<Characteristic>>() {
        Ok(list) => list.as_nonnull(),
        Err(error) => {
            error!("{what}: {error}");
            return Vec::new();
        }
    };
    let Some(list) = list else {
        error!("{what} is null!");
        return Vec::new();
    };
    list._items.as_slice()[..list._size as usize]
        .iter()
        .filter_map(|characteristic| {
            let Some(characteristic) = characteristic.declared() else {
                warn!("{what} has an unknown characteristic: {}", characteristic.0);
                return None;
            };
            let icon = collection
                .GetBeatmapCharacteristicIcon(characteristic)
                .unwrap_or_default();
            Some(CharacteristicInfo::from_game(characteristic, icon))
        })
        .collect()
}

/// The C++ `ctor`, run by the C++ `LevelLoader` once Zenject has the game's
/// objects. A soft restart builds a new `LevelLoader` and a new collection,
/// so this replaces the previous service.
pub fn initialize(collection: Gc<BeatmapCharacteristicCollection>, settings: Gc<AppStaticSettingsSO>) {
    let Some(collection) = collection.as_nonnull() else {
        error!("BeatmapCharacteristicCollection is null!");
        return;
    };
    let enabled = game_list(
        collection,
        collection.beatmapCharacteristics,
        "BeatmapCharacteristicCollection",
    );
    let disabled = game_list(
        collection,
        collection.disabledBeatmapCharacteristics,
        "Disabled BeatmapCharacteristicCollection",
    );
    let enable_360_degree_levels = settings
        .as_ref()
        .is_some_and(|settings| settings.enable360DegreeLevels);

    let subscription = registry::CHARACTERISTICS_UPDATED.subscribe(|(info, kind)| {
        match kind {
            EventKind::Registered => add(info.clone()),
            EventKind::Unregistered => remove(info),
        }
        UPDATED.invoke(&(info.clone(), *kind));
    });
    let replaced = SERVICE
        .lock()
        .expect("the characteristics lock is never poisoned")
        .replace(Service {
            collection: SafePtr::new(collection),
            enable_360_degree_levels,
            enabled,
            disabled,
            subscription,
        });
    if let Some(replaced) = replaced {
        registry::CHARACTERISTICS_UPDATED.unsubscribe(replaced.subscription);
    }

    // On initialization, add any already registered characteristics to the
    // collection.
    for info in registry::registered_characteristics() {
        add(info);
    }
}

pub fn dispose() {
    if let Some(service) = SERVICE
        .lock()
        .expect("the characteristics lock is never poisoned")
        .take()
    {
        registry::CHARACTERISTICS_UPDATED.unsubscribe(service.subscription);
    }
}

fn add(info: CharacteristicInfo) {
    let mut guard = SERVICE.lock().expect("the characteristics lock is never poisoned");
    let Some(service) = guard.as_mut() else {
        return;
    };
    let name = &info.serialized_name;
    if info.requires_360_movement && !service.enable_360_degree_levels {
        if !service
            .disabled
            .iter()
            .any(|other| other.serialized_name == *name)
        {
            service.disabled.push(info);
        }
        return;
    }
    if service
        .enabled
        .iter()
        .any(|other| other.serialized_name == *name)
    {
        return;
    }
    // A characteristic with its own SO must also be found by serialized name.
    let so = info.so();
    if !so.is_null()
        && let Some(map) = service.collection._beatmapCharacteristicsBySerializedName.as_mut()
        && let Err(error) = map.Add(Il2CppString::new(name), so) {
            error!("Failed to add characteristic {name} to the collection: {error:?}");
        }
    service.enabled.push(info);
}

fn remove(info: &CharacteristicInfo) {
    let mut guard = SERVICE.lock().expect("the characteristics lock is never poisoned");
    let Some(service) = guard.as_mut() else {
        return;
    };
    let name = &info.serialized_name;
    service
        .disabled
        .retain(|other| other.serialized_name != *name);
    if let Some(index) = service
        .enabled
        .iter()
        .position(|other| other.serialized_name == *name)
    {
        // The dictionary only carries characteristics that brought their SO.
        if service.enabled[index].characteristic_so.is_some()
            && let Some(map) = service.collection._beatmapCharacteristicsBySerializedName.as_mut()
        {
            let _ = map.Remove_TKey0(Il2CppString::new(name));
        }
        service.enabled.remove(index);
    }
}

fn find(predicate: impl Fn(&CharacteristicInfo) -> bool) -> Option<CharacteristicInfo> {
    let guard = SERVICE.lock().expect("the characteristics lock is never poisoned");
    let service = guard.as_ref()?;
    service
        .enabled
        .iter()
        .chain(&service.disabled)
        .find(|info| predicate(info))
        .cloned()
}

/// `sc_characteristic`'s successor: the value and rotation flag for a
/// serialized name, custom ones included.
pub fn by_serialized_name(serialized_name: &str) -> Option<CharacteristicInfo> {
    find(|info| info.serialized_name == serialized_name)
}

pub fn by_characteristic(characteristic: Characteristic) -> Option<CharacteristicInfo> {
    find(|info| info.sorting_order == characteristic.0)
}

pub fn enabled() -> Vec<CharacteristicInfo> {
    SERVICE
        .lock()
        .expect("the characteristics lock is never poisoned")
        .as_ref()
        .map(|service| service.enabled.clone())
        .unwrap_or_default()
}

pub fn disabled() -> Vec<CharacteristicInfo> {
    SERVICE
        .lock()
        .expect("the characteristics lock is never poisoned")
        .as_ref()
        .map(|service| service.disabled.clone())
        .unwrap_or_default()
}
