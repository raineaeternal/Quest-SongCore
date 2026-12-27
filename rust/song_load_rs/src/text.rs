//! UTF-16 text helpers for the game hooks, in the game's string encoding.

const FORBIDDEN: &[u16] = &[
    b'@' as u16, b'&' as u16, b';' as u16, b':' as u16, b'<' as u16, b'>' as u16, b'=' as u16,
    b'?' as u16, b'"' as u16, b'\'' as u16, b'\\' as u16, b'!' as u16, b'#' as u16, b'%' as u16,
    b'+' as u16, b'$' as u16, b',' as u16, b'{' as u16, b'}' as u16, b'|' as u16, b'^' as u16,
    b'[' as u16, b']' as u16, b'`' as u16,
    // The C++ table is a string literal, so its terminator is in it too.
    0,
];

/// The game escapes `/` as well, which breaks file paths, so only these
/// characters are escaped.
fn escape(url: &[u16]) -> Vec<u16> {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut escaped = Vec::with_capacity(url.len());
    for &c in url {
        if FORBIDDEN.contains(&c) {
            // Every forbidden character fits in one byte.
            let byte = c as u8;
            escaped.push(u16::from(b'%'));
            escaped.push(u16::from(HEX[usize::from(byte >> 4)]));
            escaped.push(u16::from(HEX[usize::from(byte & 0xf)]));
        } else {
            escaped.push(c);
        }
    }
    escaped
}

/// `FileHelpers.GetEscapedURLForFilePath` as SongCore replaces it. `None`
/// for text that is already a URL, which the game keeps as it is.
pub fn escaped_file_url(path: &[u16]) -> Option<String> {
    let scheme: Vec<u16> = "://".encode_utf16().collect();
    if path.windows(scheme.len()).any(|window| window == scheme.as_slice()) {
        return None;
    }
    Some(format!("file://{}", String::from_utf16_lossy(&escape(path))))
}

/// The quoted text after the first `version` key, as in PC SongCore 4e49cd3.
pub fn version_text(span: &[u16]) -> Option<&[u16]> {
    let key: Vec<u16> = "version".encode_utf16().collect();
    let index = span.windows(key.len()).position(|window| window == key.as_slice())?;
    let span = span.get(index + key.len() + 1..)?;
    let quote = u16::from(b'"');
    let opening = span.iter().position(|&c| c == quote)?;
    let span = &span[opening + 1..];
    let closing = span.iter().position(|&c| c == quote)?;
    Some(&span[..closing])
}

#[cfg(test)]
mod tests {
    use super::*;

    fn utf16(text: &str) -> Vec<u16> {
        text.encode_utf16().collect()
    }

    #[test]
    fn escapes_only_forbidden_characters() {
        let url = escaped_file_url(&utf16("/sdcard/Songs/a b#c%d/song.ogg")).unwrap();
        assert_eq!(url, "file:///sdcard/Songs/a b%23c%25d/song.ogg");
    }

    #[test]
    fn leaves_urls_alone() {
        assert_eq!(escaped_file_url(&utf16("https://example.com/a")), None);
    }

    #[test]
    fn finds_the_version_text() {
        let data = utf16(r#"{"version":"3.2.0","_version":"2.0.0"}"#);
        assert_eq!(version_text(&data), Some(utf16("3.2.0").as_slice()));
        let data = utf16(r#"{"_version": "2.6.0"}"#);
        assert_eq!(version_text(&data), Some(utf16("2.6.0").as_slice()));
        assert_eq!(version_text(&utf16("{}")), None);
        // The key at the very end leaves nothing to read.
        assert_eq!(version_text(&utf16("version")), None);
    }
}
