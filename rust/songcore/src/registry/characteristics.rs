use std::collections::BTreeMap;
use std::sync::{Mutex, MutexGuard};

use anyhow::Result;
use bs_cordl::GlobalNamespace::{
    BeatmapCharacteristic, BeatmapCharacteristicExtensions, BeatmapCharacteristicSO,
};
use bs_cordl::UnityEngine::{HideFlags, ScriptableObject, Sprite, TextureWrapMode};
use log::{error, warn};
use quest_hook::libil2cpp::{Gc, Il2CppString, NonNullGc, SafePtr, write_barrier};

use super::EventKind;
use crate::event::Event;
use crate::runtime::assert_main_thread;
use crate::types::Characteristic;
use crate::utils::ExceptionText;

/// Static, because mods register before the game starts, and stay registered through a
/// soft restart.
pub static CHARACTERISTICS: CharacteristicRegistry = CharacteristicRegistry::new();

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

    /// A new characteristic, with its `BeatmapCharacteristicSO`. Main thread.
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
        // Unity only makes `ScriptableObject`s and changes textures there.
        assert_main_thread();
        if let Some(icon) = icon.as_nonnull()
            && let Err(error) = clamp_icon(icon)
        {
            error!("Cannot clamp the icon of '{serialized_name}': {error:#}");
        }
        let mut so = new_characteristic_so().unwrap_or_else(|error| {
            error!("Cannot create the characteristic object of '{serialized_name}': {error:#}");
            Gc::null()
        });
        if let Some(characteristic) = so.as_mut() {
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
            characteristic_so: so.as_nonnull().map(SafePtr::new),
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

/// The characteristics that mods registered. Not the game's own, as in the C++ API.
pub struct CharacteristicRegistry {
    /// By serialized name.
    registered: Mutex<BTreeMap<String, CharacteristicInfo>>,
    pub updated: Event<(CharacteristicInfo, EventKind)>,
}

impl CharacteristicRegistry {
    const fn new() -> Self {
        Self { registered: Mutex::new(BTreeMap::new()), updated: Event::new() }
    }

    fn registered(&self) -> MutexGuard<'_, BTreeMap<String, CharacteristicInfo>> {
        self.registered.lock().expect("the characteristic lock is never poisoned")
    }

    pub fn all(&self) -> Vec<CharacteristicInfo> {
        self.registered().values().cloned().collect()
    }

    pub fn by_name(&self, serialized_name: &str) -> Option<CharacteristicInfo> {
        self.registered().get(serialized_name).cloned()
    }

    pub fn by_characteristic(&self, characteristic: Characteristic) -> Option<CharacteristicInfo> {
        self.registered().values().find(|info| info.sorting_order == characteristic.0).cloned()
    }

    pub fn register(&self, info: CharacteristicInfo) {
        let name = &info.serialized_name;
        let mut registered = self.registered();
        if registered.contains_key(name) {
            warn!("Characteristic '{name}' was registered more than once! not registering again");
            return;
        }
        registered.insert(name.clone(), info.clone());
        // The event may use the registry.
        drop(registered);
        self.updated.invoke(&(info, EventKind::Registered));
    }

    pub fn unregister(&self, serialized_name: &str) {
        let removed = self.registered().remove(serialized_name);
        let Some(info) = removed else {
            warn!(
                "Characteristic '{serialized_name}' was unregistered more than once! not unregistering again"
            );
            return;
        };
        self.updated.invoke(&(info, EventKind::Unregistered));
    }
}

fn clamp_icon(mut icon: NonNullGc<Sprite>) -> Result<()> {
    let texture = icon.get_texture().exception_text()?;
    if let Some(mut texture) = texture.as_nonnull() {
        texture.set_wrapMode(TextureWrapMode::Clamp).exception_text()?;
    }
    Ok(())
}

/// A `BeatmapCharacteristicSO` that a mod, not the content loader, owns.
fn new_characteristic_so() -> Result<Gc<BeatmapCharacteristicSO>> {
    let mut so =
        ScriptableObject::CreateInstance_1::<Gc<BeatmapCharacteristicSO>>().exception_text()?;
    if let Some(so) = so.as_mut() {
        // A new object has no other flags to keep.
        so.set_hideFlags(HideFlags::DontUnloadUnusedAsset).exception_text()?;
    }
    Ok(so)
}
