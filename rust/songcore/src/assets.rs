//! The PNGs in `assets`, embedded at build time, as in `cpp/include/assets.hpp`.

/// The icon of the missing-characteristic placeholder.
pub const MISSING_CHAR: &[u8] = include_bytes!("../../../assets/Resources/MissingChar.png");
/// The icon of the Lightshow characteristic.
pub const LIGHTSHOW: &[u8] = include_bytes!("../../../assets/Resources/Lightshow.png");
/// The icon of the Lawless characteristic.
pub const LAWLESS: &[u8] = include_bytes!("../../../assets/Resources/Lawless.png");
