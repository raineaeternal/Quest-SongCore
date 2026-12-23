//! The song info cache file.

use std::fs;
use std::path::Path;

use song_load_rs::cache::{BeatmapMetadata, FileCache, SongCache};
use tempfile::tempdir;

#[test]
fn survives_save_and_load() {
    let level = tempdir().unwrap();
    let file = level.path().join("cache.json");
    let song = BeatmapMetadata {
        path: level.path().to_owned(),
        fingerprint: 5,
        hash: Some("AB".into()),
        song_length: Some(120.0),
    };
    let mut cache = FileCache::new(&file);
    cache.cache_song(song.clone());
    cache.cache_song(BeatmapMetadata::new("/nonexistent".into(), 1));
    cache.cache_song(BeatmapMetadata::new("/known".into(), 1));
    cache.save_cache(&|path| path == "/known").unwrap();
    // Beatmaps that no longer exist are not saved, but known ones are not
    // checked. The level itself is saved because it exists.
    let saved = fs::read_to_string(&file).unwrap();
    assert!(!saved.contains("/nonexistent"));
    assert!(saved.contains("/known"));

    let mut loaded = FileCache::new(&file);
    assert!(loaded.reload_cache().unwrap());
    assert_eq!(loaded.get_cached_song(level.path()), Some(song));
}

#[test]
fn skips_beatmaps_that_no_longer_exist() {
    let temp = tempdir().unwrap();
    let file = temp.path().join("cache.json");
    fs::write(&file, r#"{"/nonexistent":{"directoryHash":1}}"#).unwrap();
    let mut cache = FileCache::new(&file);
    assert!(cache.reload_cache().unwrap());
    assert_eq!(cache.get_cached_song(Path::new("/nonexistent")), None);
}

#[test]
fn reads_what_the_cpp_version_wrote() {
    let level = tempdir().unwrap();
    let file = level.path().join("cache.json");
    let path = level.path().to_str().unwrap();
    fs::write(
        &file,
        format!(
            r#"{{"{path}":{{"directoryHash":-7,"sha1":"AB","songDuration":123.45600128173828}}}}"#
        ),
    )
    .unwrap();
    let mut cache = FileCache::new(&file);
    assert!(cache.reload_cache().unwrap());
    assert_eq!(
        cache.get_cached_song(level.path()),
        Some(BeatmapMetadata {
            path: level.path().to_owned(),
            fingerprint: -7,
            hash: Some("AB".into()),
            song_length: Some(123.456),
        })
    );
}

#[test]
fn reports_bad_files() {
    let level = tempdir().unwrap();
    let file = level.path().join("cache.json");
    let mut cache = FileCache::new(&file);
    assert!(cache.reload_cache().is_err());
    fs::write(&file, "{").unwrap();
    assert!(cache.reload_cache().is_err());
    fs::write(&file, format!(r#"{{"{}":{{}}}}"#, level.path().display())).unwrap();
    assert!(!cache.reload_cache().unwrap());
}
