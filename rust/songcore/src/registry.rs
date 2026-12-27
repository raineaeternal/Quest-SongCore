//! The registries: capabilities, play button disabling and custom
//! characteristics. The C++ `SongCore.cpp` held these for the C++ API; Rust
//! owns them now, and `api` exposes them through the C ABI.

use std::collections::HashMap;
use std::sync::Mutex;

use bs_cordl::GlobalNamespace::{
    BeatmapCharacteristic, BeatmapCharacteristicExtensions, BeatmapCharacteristicSO,
};
use bs_cordl::UnityEngine::{HideFlags, ScriptableObject, Sprite, TextureWrapMode};
use log::warn;
use quest_hook::libil2cpp::{Gc, Il2CppString, NonNullGc, RefType, SafePtr, write_barrier};

use crate::event::Event;
use crate::types::Characteristic;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[repr(i32)]
pub enum EventKind {
    Registered = 0,
    Unregistered = 1,
}

/// What the game is capable of with the installed mods, for map requirements.
///
/// Text is bytes, because C mods may pass any.
pub mod capabilities {
    use super::*;

    static REGISTERED: Mutex<Vec<Vec<u8>>> = Mutex::new(Vec::new());
    pub static UPDATED: Event<(Vec<u8>, EventKind)> = Event::new();

    /// Capabilities are compared without whitespace and case.
    fn sanitize(capability: &[u8]) -> Vec<u8> {
        capability
            .iter()
            // C's `isspace` also counts the vertical tab.
            .filter(|byte| !byte.is_ascii_whitespace() && **byte != b'\x0b')
            .map(u8::to_ascii_lowercase)
            .collect()
    }

    pub fn register(capability: &[u8]) {
        let mut registered = REGISTERED
            .lock()
            .expect("the capability lock is never poisoned");
        let sanitized = sanitize(capability);
        if registered.contains(&sanitized) {
            warn!(
                "Capability '{}' was registered more than once! not registering again",
                capability.escape_ascii()
            );
            return;
        }
        registered.push(sanitized);
        drop(registered);
        UPDATED.invoke(&(capability.to_owned(), EventKind::Registered));
    }

    pub fn unregister(capability: &[u8]) {
        let mut registered = REGISTERED
            .lock()
            .expect("the capability lock is never poisoned");
        let sanitized = sanitize(capability);
        let Some(index) = registered.iter().position(|other| *other == sanitized) else {
            warn!(
                "Capability '{}' was unregistered more than once! not unregistering again",
                capability.escape_ascii()
            );
            return;
        };
        registered.remove(index);
        drop(registered);
        UPDATED.invoke(&(capability.to_owned(), EventKind::Unregistered));
    }

    pub fn is_registered(capability: &[u8]) -> bool {
        REGISTERED
            .lock()
            .expect("the capability lock is never poisoned")
            .contains(&sanitize(capability))
    }

    pub fn registered() -> Vec<Vec<u8>> {
        REGISTERED
            .lock()
            .expect("the capability lock is never poisoned")
            .clone()
    }
}

/// Which mods keep the play button disabled.
pub mod play_button {
    use super::*;

    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct DisablingMod {
        pub id: Vec<u8>,
        pub reason: Vec<u8>,
    }

    static DISABLING: Mutex<Vec<DisablingMod>> = Mutex::new(Vec::new());
    pub static DISABLING_MODS_CHANGED: Event<Vec<DisablingMod>> = Event::new();

    pub fn disable(mod_id: &[u8], reason: &[u8]) {
        let mut disabling = DISABLING
            .lock()
            .expect("the play button lock is never poisoned");
        if let Some(current) = disabling.iter().find(|other| other.id == mod_id) {
            warn!(
                "Mod {} tried disabling the play button twice, which is not supported! current reason: {}, new reason: {}",
                mod_id.escape_ascii(),
                current.reason.escape_ascii(),
                reason.escape_ascii()
            );
            return;
        }
        disabling.push(DisablingMod {
            id: mod_id.to_owned(),
            reason: reason.to_owned(),
        });
        let mods = disabling.clone();
        drop(disabling);
        DISABLING_MODS_CHANGED.invoke(&mods);
    }

    pub fn enable(mod_id: &[u8]) {
        let mut disabling = DISABLING
            .lock()
            .expect("the play button lock is never poisoned");
        let Some(index) = disabling.iter().position(|other| other.id == mod_id) else {
            warn!(
                "Mod {} tried enabling the play button twice, which is not supported!",
                mod_id.escape_ascii()
            );
            return;
        };
        disabling.remove(index);
        let mods = disabling.clone();
        drop(disabling);
        DISABLING_MODS_CHANGED.invoke(&mods);
    }

    /// Takes a copy, because event handlers may call this module again.
    pub fn disabling_mods() -> Vec<DisablingMod> {
        DISABLING
            .lock()
            .expect("the play button lock is never poisoned")
            .clone()
    }
}

// Characteristics

#[derive(Clone)]
pub struct CharacteristicInfo {
    pub serialized_name: String,
    pub compound_id_part_name: String,
    pub name_localization_key: String,
    pub description_localization_key: String,
    pub sorting_order: i32,
    pub requires_360_movement: bool,
    pub contains_rotation_events: bool,
    pub icon: Option<SafePtr<Sprite>>,
    /// Set for characteristics SongCore or a mod created.
    pub characteristic_so: Option<SafePtr<BeatmapCharacteristicSO>>,
}

impl std::fmt::Debug for CharacteristicInfo {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CharacteristicInfo")
            .field("serialized_name", &self.serialized_name)
            .field("sorting_order", &self.sorting_order)
            .finish_non_exhaustive()
    }
}

fn clamp_icon(mut icon: NonNullGc<Sprite>) {
    if let Some(mut texture) = icon
        .get_texture()
        .ok()
        .and_then(|texture| texture.as_nonnull())
    {
        let _ = texture.set_wrapMode(TextureWrapMode::Clamp);
    }
}

/// A `BeatmapCharacteristicSO` that a mod, not the content loader, owns.
fn new_characteristic_so() -> Option<NonNullGc<BeatmapCharacteristicSO>> {
    let mut so = ScriptableObject::CreateInstance_1::<Gc<BeatmapCharacteristicSO>>()
        .ok()?
        .as_nonnull()?;
    // A new object has no other flags to keep.
    let _ = so.set_hideFlags(HideFlags::DontUnloadUnusedAsset);
    Some(so)
}

impl CharacteristicInfo {
    /// From one of the game's characteristics.
    pub fn from_game(characteristic: BeatmapCharacteristic, icon: Gc<Sprite>) -> Self {
        use BeatmapCharacteristicExtensions as Extensions;

        let text = |text: quest_hook::libil2cpp::Result<Gc<Il2CppString>>| {
            text.ok()
                .and_then(|text| text.as_nonnull())
                .map(|text| text.to_string_lossy())
                .unwrap_or_default()
        };
        Self {
            serialized_name: text(Extensions::SerializedName_BeatmapCharacteristic0(
                characteristic,
            )),
            compound_id_part_name: text(Extensions::CompoundIdPartName(characteristic)),
            name_localization_key: text(Extensions::NameLocalizationKey(characteristic)),
            description_localization_key: text(Extensions::HintLocalizationKey(characteristic)),
            sorting_order: characteristic as i32,
            requires_360_movement: Extensions::Requires360Movement(characteristic).unwrap_or(false),
            contains_rotation_events: Extensions::ContainsRotationEvents(characteristic)
                .unwrap_or(false),
            icon: icon.as_nonnull().map(SafePtr::new),
            characteristic_so: None,
        }
    }

    /// A new characteristic, with its `BeatmapCharacteristicSO`.
    #[allow(clippy::too_many_arguments)]
    pub fn create(
        icon: Gc<Sprite>,
        name_localization_key: &str,
        description_localization_key: &str,
        serialized_name: &str,
        compound_id_part_name: &str,
        requires_360_movement: bool,
        contains_rotation_events: bool,
        sorting_order: i32,
    ) -> Self {
        if let Some(icon) = icon.as_nonnull() {
            clamp_icon(icon);
        }
        let so = new_characteristic_so();
        if let Some(mut characteristic) = so {
            characteristic._icon = icon;
            write_barrier(&mut characteristic._icon);
            characteristic._descriptionLocalizationKey =
                Il2CppString::new(description_localization_key);
            write_barrier(&mut characteristic._descriptionLocalizationKey);
            characteristic._serializedName = Il2CppString::new(serialized_name);
            write_barrier(&mut characteristic._serializedName);
            characteristic._characteristicNameLocalizationKey =
                Il2CppString::new(name_localization_key);
            write_barrier(&mut characteristic._characteristicNameLocalizationKey);
            characteristic._compoundIdPartName = Il2CppString::new(compound_id_part_name);
            write_barrier(&mut characteristic._compoundIdPartName);
            characteristic._requires360Movement = requires_360_movement;
            characteristic._containsRotationEvents = contains_rotation_events;
            characteristic._sortingOrder = sorting_order;
        }
        Self {
            serialized_name: serialized_name.to_owned(),
            compound_id_part_name: compound_id_part_name.to_owned(),
            name_localization_key: name_localization_key.to_owned(),
            description_localization_key: description_localization_key.to_owned(),
            sorting_order,
            requires_360_movement,
            contains_rotation_events,
            icon: icon.as_nonnull().map(SafePtr::new),
            characteristic_so: so.map(SafePtr::new),
        }
    }

    pub fn icon(&self) -> Gc<Sprite> {
        self.icon.as_ref().map(SafePtr::as_gc).unwrap_or_default()
    }

    pub fn so(&self) -> Gc<BeatmapCharacteristicSO> {
        self.characteristic_so
            .as_ref()
            .map(SafePtr::as_gc)
            .unwrap_or_default()
    }
}

static CHARACTERISTICS: Mutex<Option<HashMap<String, CharacteristicInfo>>> = Mutex::new(None);
pub static CHARACTERISTICS_UPDATED: Event<(CharacteristicInfo, EventKind)> = Event::new();

fn with_characteristics<R>(f: impl FnOnce(&mut HashMap<String, CharacteristicInfo>) -> R) -> R {
    f(CHARACTERISTICS
        .lock()
        .expect("the characteristic lock is never poisoned")
        .get_or_insert_with(HashMap::new))
}

/// Only the ones a mod registered, as in the C++ API.
pub fn registered_characteristic_by_name(serialized_name: &str) -> Option<CharacteristicInfo> {
    with_characteristics(|map| map.get(serialized_name).cloned())
}

pub fn registered_characteristic(characteristic: Characteristic) -> Option<CharacteristicInfo> {
    with_characteristics(|map| {
        map.values()
            .find(|info| info.sorting_order == characteristic.0)
            .cloned()
    })
}

pub fn register_characteristic(info: CharacteristicInfo) {
    let added = with_characteristics(|map| {
        if map.contains_key(&info.serialized_name) {
            return false;
        }
        map.insert(info.serialized_name.clone(), info.clone());
        true
    });
    if !added {
        warn!(
            "Characteristic '{}' was registered more than once! not registering again",
            info.serialized_name
        );
        return;
    }
    CHARACTERISTICS_UPDATED.invoke(&(info, EventKind::Registered));
}

pub fn unregister_characteristic(serialized_name: &str) {
    let Some(info) = with_characteristics(|map| map.remove(serialized_name)) else {
        warn!(
            "Characteristic '{serialized_name}' was unregistered more than once! not unregistering again"
        );
        return;
    };
    CHARACTERISTICS_UPDATED.invoke(&(info, EventKind::Unregistered));
}

pub fn registered_characteristics() -> Vec<CharacteristicInfo> {
    with_characteristics(|map| map.values().cloned().collect())
}
