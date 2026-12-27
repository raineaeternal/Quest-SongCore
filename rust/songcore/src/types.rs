//! Stand-ins for the few game types whose values `bs_cordl` cannot hold.
//!
//! `bs_cordl` maps a C# enum to a Rust enum with only the values that the game declares. In C# an enum
//! can have any other value too, but in Rust that is undefined behaviour. So the enums whose values
//! come from maps and mods are integers here, with a constant for each value that the game declares.
//! For everything else, use `bs_cordl`.
//!
//! These name the same il2cpp classes, so quest-hook accepts them wherever the game takes its own, and
//! as the parameters of its generic types.

use beatmap_models::Difficulty as InfoDifficulty;
use bs_cordl::GlobalNamespace::{BeatmapCharacteristic, BeatmapDifficulty, GameplayType};
use quest_hook::libil2cpp::{Gc, Il2CppString, unsafe_impl_value_type};

/// Declares a C# enum without a namespace as an integer. The first constant is the default.
macro_rules! open_enum {
    (
        $(#[$attribute:meta])*
        $name:ident($repr:ty) => $class:literal {
            $default:ident = $default_value:literal,
            $($constant:ident = $value:literal,)*
        }
    ) => {
        $(#[$attribute])*
        #[repr(transparent)]
        #[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, PartialOrd, Ord)]
        pub struct $name(pub $repr);
        unsafe_impl_value_type!(in quest_hook::libil2cpp for $name => "" . $class);

        impl $name {
            pub const $default: Self = Self($default_value);
            $(pub const $constant: Self = Self($value);)*

            /// As [`Default`], for constants.
            pub const fn default() -> Self {
                Self::$default
            }
        }

        impl Default for $name {
            fn default() -> Self {
                Self::default()
            }
        }
    };
}

open_enum! {
    /// `BeatmapCharacteristic`. Lightshow is 100 and Lawless 101, and mods register more.
    Characteristic(i32) => "BeatmapCharacteristic" {
        STANDARD = 0,
        ONE_SABER = 1,
        LEGACY = 2,
        NO_ARROWS = 3,
        DEGREE_360 = 4,
        DEGREE_90 = 5,
    }
}

impl Characteristic {
    /// The game's own enum, for `bs_cordl` calls. `None` for a value the game
    /// does not declare, which that enum cannot hold.
    pub fn declared(self) -> Option<BeatmapCharacteristic> {
        Some(match self {
            Self::STANDARD => BeatmapCharacteristic::Standard,
            Self::ONE_SABER => BeatmapCharacteristic::OneSaber,
            Self::LEGACY => BeatmapCharacteristic::Legacy,
            Self::NO_ARROWS => BeatmapCharacteristic::NoArrows,
            Self::DEGREE_360 => BeatmapCharacteristic::Degree360,
            Self::DEGREE_90 => BeatmapCharacteristic::Degree90,
            _ => return None,
        })
    }
}

open_enum! {
    /// `BeatmapDifficulty`.
    Difficulty(i32) => "BeatmapDifficulty" {
        EASY = 0,
        NORMAL = 1,
        HARD = 2,
        EXPERT = 3,
        EXPERT_PLUS = 4,
    }
}

impl Difficulty {
    /// See [`Characteristic::declared`].
    pub fn declared(self) -> Option<BeatmapDifficulty> {
        Some(match self {
            Self::EASY => BeatmapDifficulty::Easy,
            Self::NORMAL => BeatmapDifficulty::Normal,
            Self::HARD => BeatmapDifficulty::Hard,
            Self::EXPERT => BeatmapDifficulty::Expert,
            Self::EXPERT_PLUS => BeatmapDifficulty::ExpertPlus,
            _ => return None,
        })
    }

    /// As an `Info.dat` names it. `None` for a value that it has no name for.
    pub fn in_info(self) -> Option<InfoDifficulty> {
        Some(match self {
            Self::EASY => InfoDifficulty::Easy,
            Self::NORMAL => InfoDifficulty::Normal,
            Self::HARD => InfoDifficulty::Hard,
            Self::EXPERT => InfoDifficulty::Expert,
            Self::EXPERT_PLUS => InfoDifficulty::ExpertPlus,
            _ => return None,
        })
    }
}

impl From<InfoDifficulty> for Difficulty {
    fn from(difficulty: InfoDifficulty) -> Self {
        match difficulty {
            InfoDifficulty::Easy => Self::EASY,
            InfoDifficulty::Normal => Self::NORMAL,
            InfoDifficulty::Hard => Self::HARD,
            InfoDifficulty::Expert => Self::EXPERT,
            InfoDifficulty::ExpertPlus => Self::EXPERT_PLUS,
        }
    }
}

open_enum! {
    /// `BeatmapDifficultyMask`, flags that the game combines.
    DifficultyMask(u8) => "BeatmapDifficultyMask" {
        NONE = 0,
        EASY = 1,
        NORMAL = 2,
        HARD = 4,
        EXPERT = 8,
        EXPERT_PLUS = 16,
        ALL = 31,
    }
}

/// `BeatmapKey`, because it has a [`Characteristic`] and a [`Difficulty`].
#[repr(C)]
#[derive(Clone, Copy)]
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
