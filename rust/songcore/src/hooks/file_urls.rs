//! Builds the file URLs the game reads covers, audio and maps from. The
//! game's own escaping turns every `/` into `%2f`, and then fails to read the
//! file. So this escapes the rest of the same characters, and never calls the
//! original.

use quest_hook::hook;
use quest_hook::libil2cpp::{Gc, Il2CppString};
use song_load_rs::text::escaped_file_url;

pub fn install() {
    install!(escape_file_path);
}

#[hook("", "FileHelpers", "GetEscapedURLForFilePath")]
fn escape_file_path(file_path: Gc<Il2CppString>) -> Gc<Il2CppString> {
    let path = file_path.as_ref().map_or(&[][..], Il2CppString::as_utf16);
    escaped_file_url(path).map_or(file_path, Il2CppString::new)
}
