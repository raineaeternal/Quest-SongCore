//! `CharacteristicSerializationHooks.cpp` and `CharacteristicsHooks.cpp`:
//! SongCore's characteristics by name and by value.

use bs_cordl::GlobalNamespace::BeatmapCharacteristicSO;
use bs_cordl::UnityEngine::Object as UnityObject;
use log::{error, info, warn};
use quest_hook::hook;
use quest_hook::libil2cpp::{ByRefMut, Gc, Il2CppObject, Il2CppString};
use songcore_core::registry;
use songcore_core::types::Characteristic;
use songcore_core::util;

/// The characteristic used when none is found.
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
// registry is used because player data can load before the scene's
// characteristics service starts.
#[hook("", "BeatmapCharacteristicExtensions", "SerializedName")]
fn characteristic_serialized_name(characteristic: Characteristic) -> Gc<Il2CppString> {
    match registry::registered_characteristic(characteristic) {
        Some(info) => util::string(&info.serialized_name),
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
    if beatmap_characteristic_from_serialized_name.original(name, ByRefMut::new(&mut *characteristic)) {
        return true;
    }
    let Some(name) = util::read(name) else {
        return false;
    };
    match registry::registered_characteristic_by_name(&name) {
        Some(info) => {
            *characteristic = Characteristic(info.sorting_order);
            true
        }
        None => false,
    }
}

fn registered_so(serialized_name: &str) -> Gc<BeatmapCharacteristicSO> {
    registry::registered_characteristic_by_name(serialized_name)
        .map(|info| info.so())
        .unwrap_or_default()
}

#[hook("", "BeatmapCharacteristicCollection", "GetBeatmapCharacteristicBySerializedName")]
fn get_beatmap_characteristic_by_serialized_name(
    this: &mut Il2CppObject,
    serialized_name: Gc<Il2CppString>,
) -> Gc<BeatmapCharacteristicSO> {
    let result = get_beatmap_characteristic_by_serialized_name.original(this, serialized_name);
    if alive(result) {
        return result;
    }
    let name = util::read_or_empty(serialized_name);
    info!(
        "GetBeatmapCharacteristicBySerializedName failed to find characteristic with serialized name '{name}'"
    );
    let result = registered_so(&name);
    if !result.is_null() {
        return result;
    }
    warn!(
        "GetBeatmapCharacteristicBySerializedName STILL failed to find characteristic with serialized name '{name}', returning '{MISSING_CHARACTERISTIC}' instead!"
    );
    registered_so(MISSING_CHARACTERISTIC)
}

/// `UnityW`'s truth: not null and not destroyed.
fn alive<T>(object: Gc<T>) -> bool {
    !object.is_null()
        && UnityObject::op_Implicit(util::cast(object)).unwrap_or_else(|error| {
            error!("Object.op_Implicit threw: {error:?}");
            false
        })
}
