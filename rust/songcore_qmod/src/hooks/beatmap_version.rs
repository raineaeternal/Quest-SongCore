//! Reads the beatmap format version out of Info.dat the way PC SongCore
//! does. The game looks for V2 first, so a map declaring both `version` and
//! `_version` gets the V2 answer and loads empty; the pattern below takes the
//! value of the first `version` key it finds and skips the parser entirely.
//! Port of https://github.com/Kylemc1413/SongCore/commit/4e49cd34448dcbc1f2ea7e56bd4d5b55a5347977

use std::sync::OnceLock;

use bs_cordl::System::Version;
use log::error;
use quest_hook::hook;
use quest_hook::libil2cpp::{Gc, Il2CppString};
use regex::Regex;

pub fn install() {
    install!(get_version,);
}

/// `version`, the one character the C++ skipped past the key, and the next
/// quoted run. The capture is the quoted value.
fn version_pattern() -> &'static Regex {
    static PATTERN: OnceLock<Regex> = OnceLock::new();
    PATTERN.get_or_init(|| {
        Regex::new(r#"version.[^"]*"([^"]*)""#)
            .expect("the version pattern is a valid regex")
    })
}

/// The game's `BeatmapSaveDataHelpers.noVersion`, which is `new Version(0, 0)`.
fn no_version() -> Gc<Version> {
    Version::New_i32_i32_2(0, 0).unwrap_or_else(|error| {
        error!("Version::new threw: {error:?}");
        Gc::null()
    })
}

/// The value of the first `version` key, as a parsed version.
fn try_get_version(text: &str) -> Option<Gc<Version>> {
    let value = version_pattern().captures(text)?.get(1)?.as_str();

    let mut parsed = Gc::<Version>::null();
    Version::TryParse(Il2CppString::new(value), (&mut parsed).into())
        .ok()?
        .then_some(parsed)
}

/// The version, or the game's "no version". Never calls the original: the
/// scan already answers every map the game's parser could.
#[hook("", "BeatmapSaveDataHelpers", "GetVersion")]
fn get_version(data: Gc<Il2CppString>) -> Gc<Version> {
    let Some(data) = data.as_ref() else {
        return no_version();
    };
    let text = data.to_string_lossy();
    // The C++ tried the first 50 characters on its own first.
    let first_pass = &text[..text.floor_char_boundary(50)];
    try_get_version(first_pass)
        .or_else(|| try_get_version(&text))
        .unwrap_or_else(no_version)
}
