//! Files from `assets/`, embedded as the C++ `IncludedAssets` did.

macro_rules! png {
    ($($name:ident => $file:literal),* $(,)?) => {$(
        pub const $name: &[u8] = include_bytes!(concat!("../../../assets/Resources/", $file));
    )*};
}

png! {
    COLORS => "Colors.png",
    CUSTOM_LEVELS_COVER => "CustomLevelsCover.png",
    CUSTOM_LEVELS_COVER_EVIL => "CustomLevelsCoverEvil.png",
    CUSTOM_WIP_LEVELS_COVER => "CustomWIPLevelsCover.png",
    DELETE_ICON => "DeleteIcon.png",
    ENVIRONMENT => "Environment.png",
    EXTRA_DIFFS_ICON => "ExtraDiffsIcon.png",
    FOLDER_ICON => "FolderIcon.png",
    GREEN_CHECK => "GreenCheck.png",
    INFO => "Info.png",
    LAWLESS => "Lawless.png",
    LIGHTSHOW => "Lightshow.png",
    MISSING_CHAR => "MissingChar.png",
    ONE_SABER => "OneSaber.png",
    RED_X => "RedX.png",
    STANDARD => "Standard.png",
    WARNING => "Warning.png",
    YELLOW_CHECK => "YellowCheck.png",
    YELLOW_X => "YellowX.png",
    PIXEL => "pixel.png",
}

pub const COLORS_BSML: &str = include_str!("../../../assets/colors.bsml");
pub const DELETE_MODAL_BSML: &str = include_str!("../../../assets/deletemodal.bsml");
pub const REQUIREMENTS_BSML: &str = include_str!("../../../assets/requirements.bsml");
