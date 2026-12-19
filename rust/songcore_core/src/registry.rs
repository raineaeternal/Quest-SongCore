//! The global registries in `SongCore.cpp`: capabilities, play button
//! disabling and custom characteristics.

use std::collections::HashMap;
use std::sync::Mutex;

use bs_cordl::GlobalNamespace::BeatmapCharacteristicSO;
use bs_cordl::UnityEngine::{ScriptableObject, Sprite, TextureWrapMode};
use quest_hook::libil2cpp::{Gc, SafePtr};
use log::warn;

use crate::event::Event;
use crate::types::{Characteristic, HideFlags};
use crate::util::{read_or_empty, string, store};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[repr(i32)]
pub enum EventKind {
    Registered = 0,
    Unregistered = 1,
}

// Capabilities

static CAPABILITIES: Mutex<Vec<String>> = Mutex::new(Vec::new());
pub static CAPABILITIES_UPDATED: Event<(String, EventKind)> = Event::new();

/// Whitespace removed, ASCII lowercased.
fn sanitize(capability: &str) -> String {
    capability
        .bytes()
        .filter(|byte| !byte.is_ascii_whitespace())
        .map(|byte| byte.to_ascii_lowercase() as char)
        .collect()
}

pub fn register_capability(capability: &str) {
    let mut registered = CAPABILITIES.lock().expect("the capabilities lock is never poisoned");
    let sanitized = sanitize(capability);
    if registered.contains(&sanitized) {
        warn!("Capability '{capability}' was registered more than once! not registering again");
        return;
    }
    registered.push(sanitized);
    drop(registered);
    CAPABILITIES_UPDATED.invoke(&(capability.to_owned(), EventKind::Registered));
}

pub fn unregister_capability(capability: &str) {
    let mut registered = CAPABILITIES.lock().expect("the capabilities lock is never poisoned");
    let sanitized = sanitize(capability);
    let Some(index) = registered.iter().position(|other| *other == sanitized) else {
        warn!("Capability '{capability}' was unregistered more than once! not unregistering again");
        return;
    };
    registered.remove(index);
    drop(registered);
    CAPABILITIES_UPDATED.invoke(&(capability.to_owned(), EventKind::Unregistered));
}

pub fn is_capability_registered(capability: &str) -> bool {
    CAPABILITIES.lock().expect("the capabilities lock is never poisoned").contains(&sanitize(capability))
}

pub fn capabilities() -> Vec<String> {
    CAPABILITIES.lock().expect("the capabilities lock is never poisoned").clone()
}

// Play button

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DisablingMod {
    pub mod_id: String,
    pub reason: String,
}

static DISABLING_MODS: Mutex<Vec<DisablingMod>> = Mutex::new(Vec::new());
pub static PLAY_BUTTON_DISABLING_MODS_CHANGED: Event<Vec<DisablingMod>> = Event::new();

pub fn disable_play_button(mod_id: &str, reason: &str) {
    let mut mods = DISABLING_MODS.lock().expect("the disabling mods lock is never poisoned");
    if let Some(existing) = mods.iter().find(|info| info.mod_id == mod_id) {
        warn!(
            "Mod {mod_id} tried disabling the play button twice, which is not supported! current reason: {}, new reason: {reason}",
            existing.reason
        );
        return;
    }
    mods.push(DisablingMod {
        mod_id: mod_id.to_owned(),
        reason: reason.to_owned(),
    });
    let snapshot = mods.clone();
    drop(mods);
    PLAY_BUTTON_DISABLING_MODS_CHANGED.invoke(&snapshot);
}

pub fn enable_play_button(mod_id: &str) {
    let mut mods = DISABLING_MODS.lock().expect("the disabling mods lock is never poisoned");
    let Some(index) = mods.iter().position(|info| info.mod_id == mod_id) else {
        warn!("Mod {mod_id} tried enabling the play button twice, which is not supported!");
        return;
    };
    mods.remove(index);
    let snapshot = mods.clone();
    drop(mods);
    PLAY_BUTTON_DISABLING_MODS_CHANGED.invoke(&snapshot);
}

pub fn disabling_mods() -> Vec<DisablingMod> {
    DISABLING_MODS.lock().expect("the disabling mods lock is never poisoned").clone()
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

fn extension<R>(name: &str, characteristic: Characteristic) -> Option<R>
where
    R: quest_hook::libil2cpp::Returned,
{
    crate::util::call_static("", "BeatmapCharacteristicExtensions", name, (characteristic,))
}

fn safe<T: quest_hook::libil2cpp::RefType>(object: Gc<T>) -> Option<SafePtr<T>> {
    (!object.is_null()).then(|| SafePtr::new(object))
}

fn clamp_icon(icon: Gc<Sprite>) {
    let mut icon = icon;
    let Some(icon) = icon.as_mut() else {
        return;
    };
    if let Ok(mut texture) = icon.get_texture()
        && let Some(texture) = texture.as_mut()
    {
        let _ = texture.set_wrapMode(TextureWrapMode::Clamp);
    }
}

fn new_characteristic_so() -> Gc<BeatmapCharacteristicSO> {
    let Ok(mut so) = ScriptableObject::CreateInstance_1::<Gc<BeatmapCharacteristicSO>>() else {
        return Gc::null();
    };
    if let Some(object) = so.as_mut() {
        let object = crate::util::object(object);
        if let Some(flags) = crate::util::call::<_, HideFlags, 0>(object, "get_hideFlags", ()) {
            let flags = HideFlags(flags.0 | HideFlags::DONT_UNLOAD_UNUSED_ASSET);
            let _: Option<()> = crate::util::call(object, "set_hideFlags", (flags,));
        }
    }
    so
}

impl CharacteristicInfo {
    /// From one of the game's characteristics.
    pub fn from_game(characteristic: Characteristic, icon: Gc<Sprite>) -> Self {
        let text = |name: &str| {
            extension::<Gc<quest_hook::libil2cpp::Il2CppString>>(name, characteristic)
                .map(read_or_empty)
                .unwrap_or_default()
        };
        Self {
            serialized_name: text("SerializedName"),
            compound_id_part_name: text("CompoundIdPartName"),
            name_localization_key: text("NameLocalizationKey"),
            description_localization_key: text("HintLocalizationKey"),
            sorting_order: characteristic.0,
            requires_360_movement: extension("Requires360Movement", characteristic).unwrap_or(false),
            contains_rotation_events: extension("ContainsRotationEvents", characteristic)
                .unwrap_or(false),
            icon: safe(icon),
            characteristic_so: None,
        }
    }

    /// From an existing `BeatmapCharacteristicSO`.
    pub fn from_so(so: Gc<BeatmapCharacteristicSO>) -> Option<Self> {
        let characteristic = so.as_ref()?;
        Some(Self {
            serialized_name: read_or_empty(characteristic._serializedName),
            compound_id_part_name: read_or_empty(characteristic._compoundIdPartName),
            name_localization_key: read_or_empty(characteristic._characteristicNameLocalizationKey),
            description_localization_key: read_or_empty(characteristic._descriptionLocalizationKey),
            sorting_order: characteristic._sortingOrder,
            requires_360_movement: characteristic._requires360Movement,
            contains_rotation_events: characteristic._containsRotationEvents,
            icon: safe(characteristic._icon),
            characteristic_so: safe(so),
        })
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
        clamp_icon(icon);
        let mut so = new_characteristic_so();
        if let Some(characteristic) = so.as_mut() {
            store(&mut characteristic._icon, icon);
            store(&mut characteristic._descriptionLocalizationKey, string(description_localization_key));
            store(&mut characteristic._serializedName, string(serialized_name));
            store(&mut characteristic._characteristicNameLocalizationKey, string(name_localization_key));
            store(&mut characteristic._compoundIdPartName, string(compound_id_part_name));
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
            icon: safe(icon),
            characteristic_so: safe(so),
        }
    }

    pub fn icon(&self) -> Gc<Sprite> {
        self.icon.as_ref().map(SafePtr::as_weak).unwrap_or_default()
    }

    pub fn so(&self) -> Gc<BeatmapCharacteristicSO> {
        self.characteristic_so
            .as_ref()
            .map(SafePtr::as_weak)
            .unwrap_or_default()
    }
}

static CHARACTERISTICS: Mutex<Option<HashMap<String, CharacteristicInfo>>> = Mutex::new(None);
pub static CHARACTERISTICS_UPDATED: Event<(CharacteristicInfo, EventKind)> = Event::new();

fn with_characteristics<R>(f: impl FnOnce(&mut HashMap<String, CharacteristicInfo>) -> R) -> R {
    f(CHARACTERISTICS.lock().expect("the characteristics lock is never poisoned").get_or_insert_with(HashMap::new))
}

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
        warn!("Characteristic '{serialized_name}' was unregistered more than once! not unregistering again");
        return;
    };
    CHARACTERISTICS_UPDATED.invoke(&(info, EventKind::Unregistered));
}

pub fn registered_characteristics() -> Vec<CharacteristicInfo> {
    with_characteristics(|map| map.values().cloned().collect())
}
