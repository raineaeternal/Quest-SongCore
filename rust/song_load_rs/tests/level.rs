//! Hashing, checking and caching level folders.

use std::fs;
use std::path::Path;
use std::sync::RwLock;

use sha1::{Digest, Sha1};
use song_load_rs::beatmap::BeatmapSource;
use song_load_rs::cache::{MemCache, get_metadata, update_metadata};
use song_load_rs::hash::{DifficultyFiles, hash_v2, hash_v4};
use song_load_rs::level::{DifficultyList, LevelFiles, set_length};
use tempfile::{TempDir, tempdir};

/// A level folder of files whose content is their own name, so that a hash
/// shows which files were read, and in which order.
fn level(files: &[&str]) -> (TempDir, BeatmapSource) {
    let temp = tempdir().unwrap();
    for file in files {
        fs::write(temp.path().join(file), file).unwrap();
    }
    let source = BeatmapSource::Directory(temp.path().to_owned());
    (temp, source)
}

/// PC SongCore hashes the files' bytes back to back, in listed order.
fn sha(content: &str) -> Option<String> {
    let digest = Sha1::digest(content);
    Some(digest.iter().map(|byte| format!("{byte:02X}")).collect())
}

/// Beatmap and lightshow names.
fn difficulties<'a>(maps: &[(&'a str, &'a str)]) -> DifficultyList<'a> {
    maps.iter()
        .map(|&(beatmap, lightshow)| DifficultyFiles {
            beatmap: Path::new(beatmap),
            lightshow: Path::new(lightshow),
        })
        .collect()
}

fn files<'a>(
    source: &'a BeatmapSource,
    audio: Option<&'a str>,
    maps: &[(&'a str, &'a str)],
) -> LevelFiles<'a> {
    LevelFiles {
        source,
        song: Path::new("song"),
        cover: Path::new("cover"),
        audio_data: audio.map(Path::new),
        difficulties: difficulties(maps),
    }
}

#[test]
fn v2_hashes_info_then_beatmaps() {
    let (_temp, source) = level(&["Info.dat", "a", "b"]);
    let hash = |maps: &[&str]| hash_v2(&source, maps.iter().map(Path::new), |_| {});
    assert_eq!(hash(&["b", "a", "b"]), sha("Info.datbab"));
    assert_eq!(hash(&["a", "missing", "b"]), sha("Info.datab"));
}

#[test]
fn v4_hashes_info_audio_then_difficulties() {
    let (_temp, source) = level(&["Info.dat", "audio", "a", "b", "light"]);
    let hash =
        |audio: &str, maps: &[_]| hash_v4(&source, Path::new(audio), difficulties(maps), |_| {});
    assert_eq!(
        hash("audio", &[("a", "light"), ("b", "")]),
        sha("Info.dataudioalightb")
    );
    // A missing beatmap skips its lightshow too.
    assert_eq!(
        hash("audio", &[("missing", "light"), ("b", "missing")]),
        sha("Info.dataudiob")
    );
    assert_eq!(hash("missing", &[("a", "light")]), None);
}

#[test]
fn lowercase_info_wins_and_info_is_required() {
    let (_temp, source) = level(&["info.dat", "Info.dat"]);
    assert_eq!(hash_v2(&source, [], |_| {}), sha("info.dat"));
    let (_temp, source) = level(&["a"]);
    assert_eq!(hash_v2(&source, [Path::new("a")], |_| {}), None);
}

#[test]
fn finds_missing_files() {
    let (temp, source) = level(&["song", "cover", "audio", "a", "light"]);
    let missing = |audio, maps: &[_]| files(&source, audio, maps).missing_file();
    let x = Some(temp.path().join("x"));
    assert_eq!(missing(None, &[("a", "")]), None);
    assert_eq!(missing(Some("audio"), &[("a", "light")]), None);
    assert_eq!(missing(Some("x"), &[]), x);
    assert_eq!(missing(None, &[("a", ""), ("x", "")]), x);
    assert_eq!(missing(None, &[("a", "x")]), x);
    // An empty name is the folder itself, not a file.
    assert!(missing(Some(""), &[]).is_some());
    assert!(missing(None, &[("", "")]).is_some());
}

#[test]
fn hash_is_cached_until_files_change() {
    let (temp, source) = level(&["Info.dat", "song", "cover", "audio", "a"]);
    let cache = RwLock::new(MemCache::default());
    let hash = |audio| files(&source, audio, &[("a", "")]).hash(&cache, |_| {});
    let v2 = hash(None);
    assert!(v2.is_some());
    // Same folder, so the V4 call must be answered from the cache.
    assert_eq!(hash(Some("audio")), v2);
    fs::write(temp.path().join("a"), "changed").unwrap();
    assert_ne!(hash(None), v2);
}

#[test]
fn length_from_the_map_is_remembered() {
    let (_temp, source) = level(&["song"]);
    let cache = RwLock::new(MemCache::default());
    let files = files(&source, None, &[]);
    assert_eq!(files.length(&cache), None);
    set_length(&cache, &source, 12.5);
    assert_eq!(files.length(&cache), Some(12.5));
}

#[test]
fn changed_files_invalidate_the_metadata() {
    let (temp, source) = level(&["a"]);
    let cache = RwLock::new(MemCache::default());
    let length = || get_metadata(&cache, &source).unwrap().song_length;
    let old = source.get_fingerprint().unwrap();
    update_metadata(&cache, &source, old, |song| song.song_length = Some(1.0));
    assert_eq!(length(), Some(1.0));

    fs::write(temp.path().join("a"), "longer").unwrap();
    assert_eq!(length(), None);
    // The old length must not survive an update either.
    let new = source.get_fingerprint().unwrap();
    update_metadata(&cache, &source, new, |song| song.hash = Some("AB".into()));
    assert_eq!(length(), None);
}
