//! What level loading needs from a level's files.
//!
//! Filenames come from the save data the game has already parsed, so Info.dat
//! is never parsed a second time.

use std::path::{Path, PathBuf};
use std::sync::{LazyLock, RwLock};

use regex::Regex;

use crate::audio;
use crate::beatmap::BeatmapSource;
use crate::cache::{SongCache, get_metadata, update_metadata};
use crate::hash::{self, DifficultyFiles};

/// The files a level's Info.dat names, whatever its version.
pub struct LevelFiles<'a> {
    pub source: &'a BeatmapSource,
    pub song: &'a Path,
    pub cover: &'a Path,
    /// V4 only.
    pub audio_data: Option<&'a Path>,
    pub difficulties: Vec<DifficultyFiles<'a>>,
}

/// The game enables both color overrides when migrating schemes from before 4.0.1.
pub fn has_legacy_color_overrides(version: &str) -> bool {
    static VERSION: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"^([0-9]+)\.([0-9]+)(?:\.([0-9]+))?(?:\.([0-9]+))?$")
            .expect("the pattern is valid")
    });
    let Some(version) = VERSION.captures(version) else {
        return false;
    };
    let numbers = version.iter().skip(1).flatten();
    let numbers: Result<Vec<i32>, _> = numbers.map(|number| number.as_str().parse()).collect();
    numbers.is_ok_and(|numbers| numbers[..] < [4, 0, 1][..])
}

impl LevelFiles<'_> {
    /// The first file Info.dat names that does not exist, under the level's
    /// location.
    pub fn missing_file(&self) -> Option<PathBuf> {
        let difficulties = self.difficulties.iter().flat_map(|difficulty| {
            let lightshow = Some(difficulty.lightshow).filter(|l| !l.as_os_str().is_empty());
            [Some(difficulty.beatmap), lightshow]
        });
        [Some(self.song), Some(self.cover), self.audio_data]
            .into_iter()
            .chain(difficulties)
            .flatten()
            .find(|name| !self.source.has_file(name))
            .map(|name| self.source.get_real_path().join(name))
    }

    /// Whether an Info.dat is V4 or later. One without a readable version is not.
    ///
    /// Like the game, this looks only at the first 50 bytes and allows a single
    /// digit for the patch. Without a patch, `4.0` is older than `4.0.0`.
    pub fn is_v4(info: &str) -> bool {
        static VERSION: LazyLock<Regex> = LazyLock::new(|| {
            Regex::new(r#""_?version"(?-u:\s)*:(?-u:\s)*"([0-9]+)\.([0-9]+)(?:\.([0-9]?))?""#)
                .expect("the pattern is valid")
        });
        let Some(version) = VERSION.captures(&info[..info.floor_char_boundary(50)]) else {
            return false;
        };
        // "4.0." matches, but its empty patch is not a number.
        let numbers = version.iter().skip(1).flatten();
        let numbers: Result<Vec<i32>, _> = numbers.map(|number| number.as_str().parse()).collect();
        numbers.is_ok_and(|numbers| numbers[..] >= [4, 0, 0][..])
    }

    /// The level hash, from the cache if the files are unchanged. `missing` gets
    /// the name of each file that does not exist.
    pub fn hash<C: SongCache + ?Sized>(
        &self,
        cache: &RwLock<C>,
        missing: impl FnMut(&Path),
    ) -> Option<String> {
        let entry = get_metadata(cache, self.source)?;
        if entry.hash.is_some() {
            return entry.hash;
        }
        let difficulties = self.difficulties.iter().copied();
        let sha1 = match self.audio_data {
            Some(audio) => hash::hash_v4(self.source, audio, difficulties, missing),
            None => hash::hash_v2(self.source, difficulties.map(|d| d.beatmap), missing),
        }?;
        update_metadata(cache, self.source, entry.fingerprint, |entry| {
            entry.hash = Some(sha1.clone());
        });
        Some(sha1)
    }

    /// The song's length in seconds, from the cache or the audio file. `None`
    /// means it has to come from the map; pass that to [`set_length`].
    pub fn length<C: SongCache + ?Sized>(&self, cache: &RwLock<C>) -> Option<f32> {
        let entry = get_metadata(cache, self.source);
        if let Some(duration) = entry.as_ref().and_then(|entry| entry.song_length) {
            return Some(duration);
        }
        let duration = audio::length(&mut *self.source.open_file(self.song).ok()?)?;
        if let Some(entry) = entry {
            update_metadata(cache, self.source, entry.fingerprint, |entry| {
                entry.song_length = Some(duration);
            });
        }
        Some(duration)
    }
}

/// Remembers a length worked out from the map.
pub fn set_length<C: SongCache + ?Sized>(cache: &RwLock<C>, level: &BeatmapSource, duration: f32) {
    if let Some(entry) = get_metadata(cache, level) {
        update_metadata(cache, level, entry.fingerprint, |entry| {
            entry.song_length = Some(duration);
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cache::MemCache;
    use crate::testing::Folder;

    fn files<'a>(
        source: &'a BeatmapSource,
        audio: Option<&'a str>,
        maps: &'a [(&'a str, &'a str)],
    ) -> LevelFiles<'a> {
        LevelFiles {
            source,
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
        let source = BeatmapSource::Directory(folder.0.clone());
        let missing = |audio, maps: &[_]| files(&source, audio, maps).missing_file();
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
        let cache = RwLock::new(MemCache::default());
        let source = BeatmapSource::Directory(folder.0.clone());
        let v2 = files(&source, None, &[("a", "")])
            .hash(&cache, |_| {})
            .unwrap();
        // Same folder, so the V4 call must be answered from the cache.
        assert_eq!(
            files(&source, Some("audio"), &[("a", "")]).hash(&cache, |_| {}),
            Some(v2.clone())
        );
        std::fs::write(folder.0.join("a"), "changed").unwrap();
        assert_ne!(
            files(&source, None, &[("a", "")]).hash(&cache, |_| {}),
            Some(v2)
        );
    }

    #[test]
    fn length_from_the_map_is_remembered() {
        let folder = Folder::new("length", &["song"]);
        let cache = RwLock::new(MemCache::default());
        let source = BeatmapSource::Directory(folder.0.clone());
        let level = files(&source, None, &[]);
        assert_eq!(level.length(&cache), None);
        set_length(&cache, &source, 12.5);
        assert_eq!(level.length(&cache), Some(12.5));
    }

    #[test]
    fn detects_v4() {
        for info in [
            r#"{"version":"4.0.0""#,
            "\u{feff}{\n  \"version\" : \"4.0.1\",",
            r#"{"_version":"10.2.3"}"#,
            r#"{"version":"4.1"}"#,
        ] {
            assert!(LevelFiles::is_v4(info), "{info}");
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
            assert!(!LevelFiles::is_v4(info), "{info}");
        }
        // Cutting at 50 bytes must not split a character.
        assert!(!LevelFiles::is_v4(&"é".repeat(40).replacen('é', "x", 1)));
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
