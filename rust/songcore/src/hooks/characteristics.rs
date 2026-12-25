//! `CharacteristicSerializationHooks.cpp` and `CharacteristicsHooks.cpp`:
//! the game's characteristic name methods answering with SongCore's
//! characteristics, which the game knows only as enum values.

use bs_cordl::GlobalNamespace::{BeatmapCharacteristicCollection, BeatmapCharacteristicSO};
use bs_cordl::UnityEngine::Object;
use log::{info, warn};
use quest_hook::hook;
use quest_hook::libil2cpp::{ByRefMut, Gc, Il2CppString, RefType};

use crate::registry;
use crate::types::Characteristic;


/// The characteristic the game falls back to when none is found.
const MISSING_CHARACTERISTIC: &str = "MissingCharacteristic";

pub fn install() {
    install!(
        characteristic_serialized_name,
        beatmap_characteristic_from_serialized_name,
        get_beatmap_characteristic_by_serialized_name,
    );
}

// The game keeps characteristics as enum values in memory but writes their
// names to PlayerData.dat, mapping every value it does not know to Standard.
// That would merge custom scores into Standard scores on the next load. The
// registry is used, not the `characteristics` service, because player data can
// load before the scene's LevelLoader has initialized the service.
#[hook("", "BeatmapCharacteristicExtensions", "SerializedName")]
fn characteristic_serialized_name(characteristic: Characteristic) -> Gc<Il2CppString> {
    match registry::registered_characteristic(characteristic) {
        Some(info) => Il2CppString::new(&info.serialized_name),
        None => characteristic_serialized_name.original(characteristic),
    }
}

#[hook("", "BeatmapCharacteristicExtensions", "BeatmapCharacteristicFromSerializedName")]
fn beatmap_characteristic_from_serialized_name(
    name: Gc<Il2CppString>,
    characteristic: ByRefMut<Characteristic>,
) -> bool {
    let mut characteristic = characteristic;
    // Built-in characteristics first, so a custom one never replaces them.
    let built_in =
        beatmap_characteristic_from_serialized_name.original(name, ByRefMut::new(&mut *characteristic));
    if built_in {
        return true;
    }
    let Some(name) = name.as_nonnull() else {
        return false;
    };
    match registry::registered_characteristic_by_name(&name.to_string_lossy()) {
        Some(info) => {
            characteristic.set(Characteristic(info.sorting_order));
            true
        }
        None => false,
    }
}

/// Null when no characteristic has this name.
fn registered_so(serialized_name: &str) -> Gc<BeatmapCharacteristicSO> {
    registry::registered_characteristic_by_name(serialized_name)
        .and_then(|info| info.characteristic_so)
        .map(|so| so.as_gc())
        .unwrap_or_default()
}

#[hook("", "BeatmapCharacteristicCollection", "GetBeatmapCharacteristicBySerializedName")]
fn get_beatmap_characteristic_by_serialized_name(
    this: &mut BeatmapCharacteristicCollection,
    serialized_name: Gc<Il2CppString>,
) -> Gc<BeatmapCharacteristicSO> {
    let result = get_beatmap_characteristic_by_serialized_name.original(this, serialized_name);
    if alive(result) {
        return result;
    }
    let name = serialized_name.as_ref().map(Il2CppString::to_string_lossy).unwrap_or_default();
    info!("GetBeatmapCharacteristicBySerializedName failed to find characteristic with serialized name '{name}'");
    let registered = registered_so(&name);
    if !registered.is_null() {
        return registered;
    }
    warn!(
        "GetBeatmapCharacteristicBySerializedName STILL failed to find characteristic with \
         serialized name '{name}', returning '{MISSING_CHARACTERISTIC}' instead!"
    );
    registered_so(MISSING_CHARACTERISTIC)
}

/// `UnityW`'s truth: not null and not destroyed.
/// TODO MOve this to utils and mkae a UnityW like wrapper for `Gc<T>` that implements `Deref` and `DerefMut` to `T` and has an `alive()` method.
fn alive<T: RefType>(object: Gc<T>) -> bool {
    object
        .cast()
        .is_ok_and(|object| Object::op_Implicit(object).unwrap_or(false))
}
