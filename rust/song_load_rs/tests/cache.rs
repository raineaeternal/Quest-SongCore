//! The cache file.

mod common;

use std::fs;

use common::Setup;
use song_load_rs::Scope;
use song_load_rs::cache::{Cache, CachedLevel, Stamps, Version};
use tempfile::tempdir;

/// Nothing here is a file: the cache only compares what a source says.
fn level(size: u64, length: f32) -> CachedLevel {
    let version = Version::File { size, modified: -7 };
    CachedLevel {
        stamps: Stamps::Files([("a".into(), version), ("b".into(), version)].into()),
        hash: "AB".repeat(20),
        length,
    }
}

#[test]
fn compares_stamps_that_do_not_come_from_files() {
    let temp = tempdir().unwrap();
    let file = temp.path().join("cache.json");
    let (a, b) = (level(1, 123.456), level(2, 0.0));
    let mut cache = Cache::load(&file);
    // Any text names a level.
    cache.insert("ftp://example.com/a".into(), a.clone());
    cache.insert("memory:b".into(), b.clone());
    cache.save(&file).unwrap();
    // No temporary file is left.
    assert_eq!(fs::read_dir(temp.path()).unwrap().count(), 1);

    let mut cache = Cache::load(&file);
    let Stamps::Files(files) = &b.stamps else { unreachable!() };
    assert_eq!(cache.get("ftp://example.com/a", &a.stamps), Some(&a));
    assert_eq!(cache.get("memory:b", &b.stamps), Some(&b));
    // Another version, a file that appeared, one that is gone, a zip, and another level.
    assert_eq!(cache.get("memory:b", &a.stamps), None);
    let mut appeared = files.clone();
    appeared.insert("c".into(), files["a"]);
    assert_eq!(cache.get("memory:b", &Stamps::Files(appeared)), None);
    let mut fewer = files.clone();
    fewer.remove("b");
    assert_eq!(cache.get("memory:b", &Stamps::Files(fewer)), None);
    assert_eq!(cache.get("memory:b", &Stamps::Zip(files["a"])), None);
    assert_eq!(cache.get("memory:c", &b.stamps), None);

    cache.retain(|level| level.starts_with("memory:"));
    cache.save(&file).unwrap();
    let cache = Cache::load(&file);
    assert_eq!(cache.get("ftp://example.com/a", &a.stamps), None);
    assert_eq!(cache.get("memory:b", &b.stamps), Some(&b));
}

#[test]
fn writes_only_changes() {
    let temp = tempdir().unwrap();
    let file = temp.path().join("cache.json");
    let mut cache = Cache::load(&file);
    cache.insert("a".into(), level(1, 1.0));
    cache.save(&file).unwrap();
    let mut cache = Cache::load(&file);
    cache.retain(|_| true);
    fs::remove_file(&file).unwrap();
    cache.save(&file).unwrap();
    assert!(!file.exists());
}

#[test]
fn a_failed_save_is_tried_again() {
    let temp = tempdir().unwrap();
    let mut cache = Cache::default();
    let level = level(1, 1.0);
    cache.insert("a".into(), level.clone());
    assert!(cache.save(&temp.path().join("missing/cache.json")).is_err());
    let file = temp.path().join("cache.json");
    cache.save(&file).unwrap();
    assert!(Cache::load(&file).get("a", &level.stamps).is_some());
}

#[tokio::test]
async fn replaces_a_file_it_cannot_use() {
    let mut setup = Setup::new();
    setup.add("songs/a");
    setup.refresh(Scope::New).await;
    let (file, id) = (setup.path("cache.json"), setup.level("songs/a").id.clone());
    let good = fs::read_to_string(&file).unwrap();
    let other_format = good.replace(r#""format":1"#, r#""format":2"#);
    assert_ne!(other_format, good);
    // Cut off, not JSON, and empty.
    for bad in [&other_format, &good[..good.len() / 2], "{}", ""] {
        fs::write(&file, bad).unwrap();
        setup.restart();
        setup.refresh(Scope::New).await;
        assert_eq!(setup.level("songs/a").id, id);
        assert_eq!(fs::read_to_string(&file).unwrap(), good);
    }
    // From a save that a crash interrupted.
    fs::write(setup.path("cache.json.tmp"), "{").unwrap();
    setup.restart();
    setup.refresh(Scope::New).await;
    assert_eq!(setup.level("songs/a").id, id);
}

#[tokio::test]
async fn counts_only_while_the_files_are_the_same() {
    let mut setup = Setup::new();
    setup.add("wip/a");
    setup.refresh(Scope::New).await;
    let file = setup.path("cache.json");
    let saved = fs::read_to_string(&file).unwrap().replace(r#""length":1.0"#, r#""length":4.0"#);
    fs::write(&file, &saved).unwrap();
    setup.restart();
    setup.refresh(Scope::New).await;
    assert_eq!(setup.level("wip/a").duration, 4.0);

    setup.touch("wip/a/cover");
    setup.restart();
    setup.refresh(Scope::New).await;
    assert_eq!(setup.level("wip/a").duration, 1.0);
}

#[tokio::test]
async fn an_unknown_length_is_0_until_the_file_changes() {
    let mut setup = Setup::new();
    setup.add("wip/a");
    setup.write("wip/a/song", "not audio");
    setup.refresh(Scope::New).await;
    assert_eq!(setup.level("wip/a").duration, 0.0);
    setup.write("wip/a/song", common::wav(2.0));
    setup.restart();
    setup.refresh(Scope::New).await;
    assert_eq!(setup.level("wip/a").duration, 2.0);
}

#[tokio::test]
async fn forgets_levels_that_are_gone() {
    let mut setup = Setup::new();
    setup.add("songs/a");
    setup.add("songs/b");
    setup.refresh(Scope::New).await;
    setup.delete("songs/a");
    setup.refresh(setup.folders(&["songs/a"])).await;
    let saved = fs::read_to_string(setup.path("cache.json")).unwrap();
    assert!(!saved.contains("songs/a") && saved.contains("songs/b"), "{saved}");
}
