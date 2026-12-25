//! The PNGs in `assets`, embedded at build time, as in `cpp/include/assets.hpp`.

/// The icon of the missing-characteristic placeholder.
pub const MISSING_CHAR: &[u8] = include_bytes!("../../../assets/Resources/MissingChar.png");

/// The icon of the Lightshow characteristic.
pub const LIGHTSHOW: &[u8] = include_bytes!("../../../assets/Resources/Lightshow.png");

/// The icon of the Lawless characteristic.
pub const LAWLESS: &[u8] = include_bytes!("../../../assets/Resources/Lawless.png");

/// The covers of the level packs.
pub const CUSTOM_LEVELS_COVER: &[u8] =
    include_bytes!("../../../assets/Resources/CustomLevelsCover.png");

pub const CUSTOM_LEVELS_COVER_EVIL: &[u8] =
    include_bytes!("../../../assets/Resources/CustomLevelsCoverEvil.png");

pub const CUSTOM_WIP_LEVELS_COVER: &[u8] =
    include_bytes!("../../../assets/Resources/CustomWIPLevelsCover.png");
