//! What level loading needs from a level's folder.
//!
//! Filenames come from the save data the game has already parsed, so Info.dat
//! is never parsed a second time.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use crate::audio;
use crate::cache::Cache;
use crate::hash::{self, DifficultyFiles};

/// The files a level's Info.dat names, relative to its folder.
pub struct LevelFiles<'a> {
    pub folder: &'a Path,
    pub song: &'a Path,
    pub cover: &'a Path,
    /// V4 only.
    pub audio_data: Option<&'a Path>,
    pub difficulties: Vec<DifficultyFiles<'a>>,
}

/// `info.dat` takes priority over `Info.dat`.
pub fn info_path(folder: &Path) -> Option<PathBuf> {
    ["info.dat", "Info.dat"]
        .into_iter()
        .map(|name| folder.join(name))
        .find(|path| path.is_file())
}

/// A text file, up to its first invalid UTF-8, so a damaged file fails in the
/// JSON parser.
pub fn read_text(path: &Path) -> io::Result<String> {
    Ok(match String::from_utf8(fs::read(path)?) {
        Ok(text) => text,
        Err(error) => {
            let valid = error.utf8_error().valid_up_to();
            let mut bytes = error.into_bytes();
            bytes.truncate(valid);
            String::from_utf8(bytes).unwrap_or_default()
        }
    })
}

/// Whether an Info.dat is V4 or later. One without a readable version is not.
///
/// Like the game, this looks only at the first 50 bytes and allows a single
/// digit for the patch. Without a patch, `4.0` is older than `4.0.0`.
pub fn is_v4(info: &str) -> bool {
    let start = &info.as_bytes()[..info.len().min(50)];
    let version = (0..start.len()).find_map(|at| version_at(&start[at..]));
    version.is_some_and(|(major, minor, patch)| {
        let Some(major) = parse(major) else {
            return false;
        };
        let Some(minor) = parse(minor) else {
            return false;
        };
        // "4.0." matches but is not a version.
        let Some(patch) = patch.map_or(Some(-1), parse) else {
            return false;
        };
        (major, minor, patch) >= (4, 0, 0)
    })
}

fn parse(digits: &[u8]) -> Option<i32> {
    std::str::from_utf8(digits).ok()?.parse().ok()
}

type Version<'a> = (&'a [u8], &'a [u8], Option<&'a [u8]>);

/// Matches `"_?version"\s*:\s*"[0-9]+\.[0-9]+\.?[0-9]?"` at the start of `text`.
fn version_at(text: &[u8]) -> Option<Version<'_>> {
    let text = text.strip_prefix(b"\"")?;
    let text = text.strip_prefix(b"_").unwrap_or(text);
    let text = skip_space(text.strip_prefix(b"version\"")?);
    let text = skip_space(text.strip_prefix(b":")?);
    let text = text.strip_prefix(b"\"")?;
    let (major, text) = digits(text)?;
    let (minor, text) = digits(text.strip_prefix(b".")?)?;
    let Some(text) = text.strip_prefix(b".") else {
        return text.starts_with(b"\"").then_some((major, minor, None));
    };
    let patch = &text[..text.iter().position(|&byte| byte == b'"')?];
    (patch.len() <= 1 && patch.iter().all(u8::is_ascii_digit)).then_some((
        major,
        minor,
        Some(patch),
    ))
}

fn skip_space(text: &[u8]) -> &[u8] {
    let end = text
        .iter()
        .position(|byte| !(byte.is_ascii_whitespace() || *byte == b'\x0b'));
    &text[end.unwrap_or(text.len())..]
}

/// Splits off at least one digit.
fn digits(text: &[u8]) -> Option<(&[u8], &[u8])> {
    let end = text.iter().position(|byte| !byte.is_ascii_digit())?;
    (end > 0).then(|| text.split_at(end))
}

/// The game enables both color overrides when migrating schemes from before 4.0.1.
pub fn has_legacy_color_overrides(version: &str) -> bool {
    let components: Option<Vec<i32>> = version
        .split('.')
        .map(|part| {
            let digits = part.bytes().all(|byte| byte.is_ascii_digit());
            digits.then(|| part.parse().ok()).flatten()
        })
        .collect();
    match components.as_deref() {
        Some([major, minor]) => (*major, *minor, 0) < (4, 0, 1),
        Some([major, minor, patch] | [major, minor, patch, _]) => {
            (*major, *minor, *patch) < (4, 0, 1)
        }
        _ => false,
    }
}

impl LevelFiles<'_> {
    /// The first file Info.dat names that does not exist.
    pub fn missing_file(&self) -> Option<PathBuf> {
        let difficulties = self.difficulties.iter().flat_map(|difficulty| {
            let lightshow = Some(difficulty.lightshow).filter(|l| !l.as_os_str().is_empty());
            [Some(difficulty.beatmap), lightshow]
        });
        [Some(self.song), Some(self.cover), self.audio_data]
            .into_iter()
            .chain(difficulties)
            .flatten()
            .map(|name| self.folder.join(name))
            .find(|path| !path.is_file())
    }

    /// The level hash, from the cache if the folder is unchanged.
    pub fn hash(&self, cache: &Cache, missing: impl FnMut(&Path)) -> Option<String> {
        let entry = cache.get(self.folder)?;
        if entry.sha1.is_some() {
            return entry.sha1;
        }
        let difficulties = self.difficulties.iter().copied();
        let sha1 = match self.audio_data {
            Some(audio) => hash::hash_v4(self.folder, audio, difficulties, missing),
            None => hash::hash_v2(self.folder, difficulties.map(|d| d.beatmap), missing),
        }?;
        cache.update(self.folder, entry.directory_hash, |entry| {
            entry.sha1 = Some(sha1.clone());
        });
        Some(sha1)
    }

    /// The song's length in seconds, from the cache or the audio file. `None`
    /// means it has to come from the map; pass that to [`set_length`].
    pub fn length(&self, cache: &Cache) -> Option<f32> {
        let entry = cache.get(self.folder);
        if let Some(duration) = entry.as_ref().and_then(|entry| entry.duration) {
            return Some(duration);
        }
        let duration = audio::length(&self.folder.join(self.song))?;
        if let Some(entry) = entry {
            cache.update(self.folder, entry.directory_hash, |entry| {
                entry.duration = Some(duration);
            });
        }
        Some(duration)
    }
}

/// Remembers a length worked out from the map.
pub fn set_length(cache: &Cache, folder: &Path, duration: f32) {
    if let Some(entry) = cache.get(folder) {
        cache.update(folder, entry.directory_hash, |entry| {
            entry.duration = Some(duration);
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::Folder;

    fn files<'a>(
        folder: &'a Folder,
        audio: Option<&'a str>,
        maps: &'a [(&'a str, &'a str)],
    ) -> LevelFiles<'a> {
        LevelFiles {
            folder: &folder.0,
            song: Path::new("song"),
            cover: Path::new("cover"),
            audio_data: audio.map(Path::new),
            difficulties: maps
                .iter()
                .map(|(beatmap, lightshow)| DifficultyFiles {
                    beatmap: Path::new(beatmap),
                    lightshow: Path::new(lightshow),
                })
                .collect(),
        }
    }

    #[test]
    fn finds_missing_files() {
        let folder = Folder::new("missing", &["song", "cover", "audio", "a", "light"]);
        let missing = |audio, maps: &[_]| files(&folder, audio, maps).missing_file();
        assert_eq!(missing(None, &[("a", "")]), None);
        assert_eq!(missing(Some("audio"), &[("a", "light")]), None);
        assert_eq!(missing(Some("x"), &[]), Some(folder.0.join("x")));
        assert_eq!(
            missing(None, &[("a", ""), ("x", "")]),
            Some(folder.0.join("x"))
        );
        assert_eq!(missing(None, &[("a", "x")]), Some(folder.0.join("x")));
        // An empty name is the folder itself, not a file.
        assert!(missing(Some(""), &[]).is_some());
        assert!(missing(None, &[("", "")]).is_some());
    }

    #[test]
    fn hash_is_cached_until_files_change() {
        let folder = Folder::new("hash-cached", &["Info.dat", "song", "cover", "audio", "a"]);
        let cache = Cache::default();
        let v2 = files(&folder, None, &[("a", "")])
            .hash(&cache, |_| {})
            .unwrap();
        // Same folder, so the V4 call must be answered from the cache.
        assert_eq!(
            files(&folder, Some("audio"), &[("a", "")]).hash(&cache, |_| {}),
            Some(v2.clone())
        );
        std::fs::write(folder.0.join("a"), "changed").unwrap();
        assert_ne!(
            files(&folder, None, &[("a", "")]).hash(&cache, |_| {}),
            Some(v2)
        );
    }

    #[test]
    fn length_from_the_map_is_remembered() {
        let folder = Folder::new("length", &["song"]);
        let cache = Cache::default();
        let level = files(&folder, None, &[]);
        assert_eq!(level.length(&cache), None);
        set_length(&cache, &folder.0, 12.5);
        assert_eq!(level.length(&cache), Some(12.5));
    }

    #[test]
    fn text_stops_at_invalid_utf8() {
        let folder = Folder::new("text", &[]);
        let path = folder.0.join("text");
        std::fs::write(&path, b"a\xc3\xa9\xf0\x9f\x98\x80\xffb").unwrap();
        assert_eq!(read_text(&path).unwrap(), "a\u{e9}\u{1f600}");
        assert!(read_text(&folder.0.join("missing")).is_err());
    }

    #[test]
    fn detects_v4() {
        for info in [
            r#"{"version":"4.0.0""#,
            "\u{feff}{\n  \"version\" : \"4.0.1\",",
            r#"{"_version":"10.2.3"}"#,
            r#"{"version":"4.1"}"#,
        ] {
            assert!(is_v4(info), "{info}");
        }
        for info in [
            "",
            "{}",
            r#"{"_version":"2.1.0"}"#,
            r#"{"version":"3.9.9"}"#,
            r#"{"version":"4.0"}"#,
            r#"{"version":"4.0."}"#,
            r#"{"version":"4.0.10"}"#,
            r#"{"version":"4"}"#,
            r#"{"version":4.0}"#,
            r#"{"version":"99999999999.0.0"}"#,
            r#"{"song":{"title":"a very long title here, then"},"version":"4.0.0"}"#,
        ] {
            assert!(!is_v4(info), "{info}");
        }
        // Cutting at 50 bytes must not split a character.
        assert!(!is_v4(&"é".repeat(40).replacen('é', "x", 1)));
    }

    #[test]
    fn legacy_color_override_versions() {
        for version in ["4.0", "4.0.0", "4.0.0.9", "3.9.9", "2.0.0"] {
            assert!(has_legacy_color_overrides(version), "{version}");
        }
        for version in [
            "",
            "4",
            "4.0.1",
            "4.1",
            "4.0.0.",
            "-1.0",
            "+3.0",
            "4.0.0.0.0",
            "4.0.0b",
            "99999999999.0",
        ] {
            assert!(!has_legacy_color_overrides(version), "{version}");
        }
    }
}
