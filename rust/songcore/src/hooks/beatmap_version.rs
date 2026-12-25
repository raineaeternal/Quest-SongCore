//! Reads the beatmap format version out of Info.dat the way PC SongCore
//! does. The game looks for V2 first, so a map declaring both `version` and
//! `_version` gets the V2 answer and loads empty. This takes the value of the
//! first `version` key instead, and skips the game's parser entirely.
//! Port of https://github.com/Kylemc1413/SongCore/commit/4e49cd34448dcbc1f2ea7e56bd4d5b55a5347977

use bs_cordl::System::Version;
use log::error;
use quest_hook::hook;
use quest_hook::libil2cpp::{Gc, Il2CppString};
use song_load_rs::text::version_text;

pub fn install() {
    install!(get_version);
}

/// The version, or the game's "no version". Never calls the original: the
/// scan already answers every map the game's parser could.
#[hook("", "BeatmapSaveDataHelpers", "GetVersion")]
fn get_version(data: Gc<Il2CppString>) -> Gc<Version> {
    let text = data.as_ref().map_or(&[][..], Il2CppString::as_utf16);
    // It is nearly always at the start, and maps can be large.
    let start = &text[..text.len().min(50)];
    find_version(start).or_else(|| find_version(text)).unwrap_or_else(no_version)
}

fn find_version(text: &[u16]) -> Option<Gc<Version>> {
    let version = String::from_utf16_lossy(version_text(text)?);
    let mut parsed: Gc<Version> = Gc::null();
    match Version::TryParse(Il2CppString::new(version), (&mut parsed).into()) {
        Ok(valid) => valid.then_some(parsed),
        Err(error) => {
            error!("Version.TryParse threw: {error:?}");
            None
        }
    }
}

/// The game's `BeatmapSaveDataHelpers.noVersion`, which is `new Version(0, 0)`.
fn no_version() -> Gc<Version> {
    Version::New_i32_i32_2(0, 0).unwrap_or_else(|error| {
        error!("Version::new threw: {error:?}");
        Gc::null()
    })
}
