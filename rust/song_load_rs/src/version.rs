//! Port of `src/Utils/SaveDataVersion.cpp` on `main`, which picks the V3 or V4
//! loader for an Info.dat.

use std::fs::File;
use std::io::Read;
use std::path::Path;

/// `SongCore::Version`. Built from `System.Version`, so a two part version has
/// a patch of -1, and `4.0` is older than `4.0.0`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub struct Version {
    pub major: i32,
    pub minor: i32,
    pub patch: i32,
}

impl Version {
    pub const NONE: Version = Version::new(0, 0, 0);
    pub const V4: Version = Version::new(4, 0, 0);

    pub const fn new(major: i32, minor: i32, patch: i32) -> Self {
        Self {
            major,
            minor,
            patch,
        }
    }

    /// `new System.Version(text)`, or `None` where it throws.
    fn parse_system(text: &str) -> Option<Self> {
        let parts: Vec<&str> = text.split('.').collect();
        if !(2..=4).contains(&parts.len()) {
            return None;
        }
        let mut numbers = parts.iter().map(|part| part.parse::<i32>().ok());
        let major = numbers.next()??;
        let minor = numbers.next()??;
        let patch = match numbers.next() {
            Some(patch) => patch?,
            None => -1,
        };
        // The revision is checked but not kept.
        if let Some(revision) = numbers.next() {
            revision?;
        }
        Some(Self::new(major, minor, patch))
    }
}

/// The value of the first `"version"` or `"_version"` key that the regex in
/// `GetVersion` accepts: `D+.D+`, then an optional `.` and one optional digit.
fn find_version(data: &[u8]) -> Option<&str> {
    let is_space = |byte: &u8| matches!(byte, b' ' | b'\t' | b'\n' | b'\r' | 0x0b | 0x0c);
    for start in 0..data.len() {
        let mut rest = &data[start..];
        let Some(after) = rest.strip_prefix(b"\"") else {
            continue;
        };
        rest = after.strip_prefix(b"_").unwrap_or(after);
        let Some(after) = rest.strip_prefix(b"version\"") else {
            continue;
        };
        rest = after;
        while rest.first().is_some_and(is_space) {
            rest = &rest[1..];
        }
        let Some(after) = rest.strip_prefix(b":") else {
            continue;
        };
        rest = after;
        while rest.first().is_some_and(is_space) {
            rest = &rest[1..];
        }
        let Some(value) = rest.strip_prefix(b"\"") else {
            continue;
        };
        let Some(end) = value.iter().position(|&byte| byte == b'"') else {
            continue;
        };
        let value = &value[..end];
        if matches_version_pattern(value) {
            return std::str::from_utf8(value).ok();
        }
    }
    None
}

/// Whether all of `value` matches `[0-9]+\.[0-9]+\.?[0-9]?`.
fn matches_version_pattern(value: &[u8]) -> bool {
    let digits = |text: &[u8]| text.iter().take_while(|byte| byte.is_ascii_digit()).count();
    let major = digits(value);
    if major == 0 || value.get(major) != Some(&b'.') {
        return false;
    }
    let rest = &value[major + 1..];
    let minor = digits(rest);
    if minor == 0 {
        return false;
    }
    match &rest[minor..] {
        [] | [b'.'] => true,
        [b'.', digit] => digit.is_ascii_digit(),
        _ => false,
    }
}

/// `GetVersion`: only the first 50 bytes are searched.
pub fn from_data(data: &[u8]) -> Version {
    let data = &data[..data.len().min(50)];
    find_version(data)
        .and_then(Version::parse_system)
        .unwrap_or(Version::NONE)
}

/// `VersionFromFilePath`.
pub fn from_file(path: &Path) -> Version {
    if !path.is_file() {
        return Version::NONE;
    }
    let Ok(file) = File::open(path) else {
        return Version::NONE;
    };
    let mut start = Vec::with_capacity(50);
    if file.take(50).read_to_end(&mut start).is_err() {
        return Version::NONE;
    }
    from_data(&start)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions() {
        assert_eq!(
            from_data(br#"{"_version":"2.0.0","_songName":"x"}"#),
            Version::new(2, 0, 0)
        );
        assert_eq!(
            from_data(br#"{ "version" : "4.0.1" }"#),
            Version::new(4, 0, 1)
        );
        assert_eq!(from_data(br#"{"version":"4.0"}"#), Version::new(4, 0, -1));
        assert!(from_data(br#"{"version":"4.0"}"#) < Version::V4);
        // The regex accepts a trailing dot, which System.Version rejects.
        assert_eq!(from_data(br#"{"version":"4.0."}"#), Version::NONE);
        // Only one digit may follow the second dot.
        assert_eq!(from_data(br#"{"version":"4.0.10"}"#), Version::NONE);
        assert_eq!(from_data(br#"{"version":"4.12"}"#), Version::new(4, 12, -1));
        assert_eq!(from_data(br#"{"version":"x","_version":"3.3.0"}"#), Version::new(3, 3, 0));
        let late = format!("{{{}\"version\":\"4.0.0\"}}", " ".repeat(40));
        assert_eq!(from_data(late.as_bytes()), Version::NONE);
    }
}
