//! Builds the file URLs the game reads covers, audio and maps from. The
//! game's own escaping includes `/` in its forbidden set, which breaks every
//! path, so escape the same charset without it.

use quest_hook::hook;
use quest_hook::libil2cpp::{Gc, Il2CppString};

pub fn install() {
    install!(escape_file_path,);
}
/// The characters the game escapes, none of which it should.
const FORBIDDEN: &[u8] = b"@&;:<>=?\"'\\!#%+$,{}|^[]`";

/// Percent-escapes the forbidden ASCII characters. The set is ASCII, so
/// everything else survives unchanged, as it did in the C++ that escaped
/// UTF-16 code units one by one.
fn escape(url: &str) -> String {
    let mut escaped = String::with_capacity(url.len());
    for character in url.chars() {
        let ascii = u8::try_from(character)
            .ok()
            .filter(|byte| FORBIDDEN.contains(byte));
        match ascii {
            Some(byte) => escaped.push_str(&format!("%{byte:02x}")),
            None => escaped.push(character),
        }
    }
    escaped
}

/// The game's escaping turns every `/` into `%2f` and then fails to read the
/// file, so only escape the rest of the set. Never calls the original.
#[hook("", "FileHelpers", "GetEscapedURLForFilePath")]
fn escape_file_path(file_path: Gc<Il2CppString>) -> Gc<Il2CppString> {
    let url = file_path
        .as_ref()
        .map_or_else(String::new, |path| path.to_string_lossy());
    if url.contains("://") {
        return file_path;
    }
    Il2CppString::new(format!("file://{}", escape(&url)))
}
