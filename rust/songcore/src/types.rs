//! `i32` stand-ins for game enums that SongCore extends.
//!
//! `bs_cordl` maps `BeatmapCharacteristic`, `BeatmapDifficulty` and
//! `GameplayType` to closed Rust enums. SongCore stores values outside them
//! (Lightshow is 100, Lawless 101, and mods register more), and a Rust enum
//! holding an undeclared value is undefined behaviour. These types name the
//! same il2cpp classes, so quest-hook accepts them wherever the game takes
//! the enums.
//!
//! TODO: while `loader.rs` still names the game's enums through `bs_cordl`,
//! some of these mirror only what the C++ hooks ported on `dev/rust-interop`
//! will need, so rustc would call them dead. They go with that TODO.
#![allow(dead_code)]

use quest_hook::libil2cpp::{
    GenericCache, Gc, Il2CppClass, Il2CppString, unsafe_impl_value_type,
};

macro_rules! int_enum {
    ($name:ident => $namespace:literal . $class:literal) => {
        #[repr(transparent)]
        #[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Default, PartialOrd, Ord)]
        pub struct $name(pub i32);
        unsafe_impl_value_type!(in quest_hook::libil2cpp for $name => $namespace . $class);
    };
}

int_enum!(Characteristic => "" . "BeatmapCharacteristic");
int_enum!(Difficulty => "" . "BeatmapDifficulty");
int_enum!(GameplayType => "" . "GameplayType");
// Custom maps place notes on layers past the declared ones.
int_enum!(NoteLineLayer => "" . "NoteLineLayer");
// Flags, so any combination of bits is valid.
int_enum!(HideFlags => "UnityEngine" . "HideFlags");

/// `BeatmapDifficultyMask`, a `byte` of flags.
#[repr(transparent)]
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Default)]
pub struct DifficultyMask(pub u8);
unsafe_impl_value_type!(in quest_hook::libil2cpp for DifficultyMask => "" . "BeatmapDifficultyMask");

impl HideFlags {
    pub const DONT_UNLOAD_UNUSED_ASSET: i32 = 32;
}

impl GameplayType {
    pub const BEAT_SABER: Self = Self(0);
}

/// `BeatmapKey`.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct BeatmapKey {
    pub characteristic: Characteristic,
    pub difficulty: Difficulty,
    pub level_id: Gc<Il2CppString>,
    pub gameplay_type: GameplayType,
}
unsafe_impl_value_type!(in quest_hook::libil2cpp for BeatmapKey => "" . "BeatmapKey");

impl BeatmapKey {
    pub fn level_id(&self) -> String {
        self.level_id
            .as_ref()
            .map(Il2CppString::to_string_lossy)
            .unwrap_or_default()
    }
}

fn value_tuple<G: quest_hook::libil2cpp::Generics + 'static>(
    cache: &'static GenericCache<Il2CppClass>,
    name: &str,
) -> &'static Il2CppClass {
    cache.get::<G>(|| {
        Il2CppClass::find("System", name)
            .and_then(|class| class.make_generic::<G>().ok().flatten())
            .unwrap_or_else(|| panic!("System.{name} could not be instantiated"))
    })
}

/// `ValueTuple<BeatmapCharacteristic, BeatmapDifficulty>`.
#[repr(C)]
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct CharacteristicDifficulty {
    pub characteristic: Characteristic,
    pub difficulty: Difficulty,
}
unsafe_impl_value_type!(in quest_hook::libil2cpp for CharacteristicDifficulty => "System" . "ValueTuple`2" {
    static CLASS: GenericCache<Il2CppClass> = GenericCache::new();
    value_tuple::<(Characteristic, Difficulty)>(&CLASS, "ValueTuple`2")
});

/// `ValueTuple<GameplayType, BeatmapCharacteristic, BeatmapDifficulty>`, the
/// key of `BeatmapLevel`'s basic data.
#[repr(C)]
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct BasicDataKey {
    pub gameplay_type: GameplayType,
    pub characteristic: Characteristic,
    pub difficulty: Difficulty,
}
unsafe_impl_value_type!(in quest_hook::libil2cpp for BasicDataKey => "System" . "ValueTuple`3" {
    static CLASS: GenericCache<Il2CppClass> = GenericCache::new();
    value_tuple::<(GameplayType, Characteristic, Difficulty)>(&CLASS, "ValueTuple`3")
});

/// Reinterprets a pointer to a generic instance over a mirror type as the
/// `bs_cordl` instance over the enum it mirrors. Both name the same il2cpp
/// class; only Rust's view of the elements differs.
pub fn reinterpret<T, U>(object: Gc<T>) -> Gc<U> {
    Gc::new(object.get_pointer().cast_mut().cast())
}
