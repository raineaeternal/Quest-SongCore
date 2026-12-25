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

use bs_cordl::GlobalNamespace::{BeatmapCharacteristic, BeatmapDifficulty};
use bs_cordl::System::{ValueTuple_2, ValueTuple_3};
use quest_hook::libil2cpp::{Gc, Il2CppString, Type, unsafe_impl_value_type};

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

/// `BeatmapDifficultyMask`, a `byte` of flags.
#[repr(transparent)]
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Default)]
pub struct DifficultyMask(pub u8);
unsafe_impl_value_type!(in quest_hook::libil2cpp for DifficultyMask => "" . "BeatmapDifficultyMask");

impl Characteristic {
    /// The game's own enum, for `bs_cordl` calls. `None` for a value the game
    /// does not declare, which that enum cannot hold.
    pub fn declared(self) -> Option<BeatmapCharacteristic> {
        Some(match self.0 {
            0 => BeatmapCharacteristic::Standard,
            1 => BeatmapCharacteristic::OneSaber,
            2 => BeatmapCharacteristic::Legacy,
            3 => BeatmapCharacteristic::NoArrows,
            4 => BeatmapCharacteristic::Degree360,
            5 => BeatmapCharacteristic::Degree90,
            _ => return None,
        })
    }
}

impl Difficulty {
    /// See [`Characteristic::declared`].
    pub fn declared(self) -> Option<BeatmapDifficulty> {
        Some(match self.0 {
            0 => BeatmapDifficulty::Easy,
            1 => BeatmapDifficulty::Normal,
            2 => BeatmapDifficulty::Hard,
            3 => BeatmapDifficulty::Expert,
            4 => BeatmapDifficulty::ExpertPlus,
            _ => return None,
        })
    }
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
    /// The game's key, with values that its enums do not declare.
    pub fn of(key: &bs_cordl::GlobalNamespace::BeatmapKey) -> Self {
        // SAFETY: the same C# struct, and C# enums are integers.
        unsafe { std::ptr::from_ref(key).cast::<Self>().read() }
    }

    pub fn level_id(&self) -> String {
        self.level_id
            .as_ref()
            .map(Il2CppString::to_string_lossy)
            .unwrap_or_default()
    }
}

/// `ValueTuple<BeatmapCharacteristic, BeatmapDifficulty>`.
#[repr(C)]
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct CharacteristicDifficulty {
    pub characteristic: Characteristic,
    pub difficulty: Difficulty,
}
unsafe_impl_value_type!(in quest_hook::libil2cpp for CharacteristicDifficulty => "System" . "ValueTuple`2" {
    <ValueTuple_2<Characteristic, Difficulty> as Type>::class()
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
    <ValueTuple_3<GameplayType, Characteristic, Difficulty> as Type>::class()
});

