//! The cache file.

mod common;

use std::fs;

use common::Setup;
use song_load_rs::cache::{Cache, CachedLevel, Stamp, Version};
use song_load_rs::queue::Scope;
use tempfile::tempdir;

/// Nothing here is a file: the cache only compares what a source says.
fn level(size: u64, length: f32) -> CachedLevel {
    let stamp = |name: &str, version| Stamp { name: name.into(), version };
    CachedLevel {
        stamps: vec![
            stamp("", Some(Version::File { size, modified: -7 })),
            stamp("missing", None),
        ],
        hash: "AB".repeat(20),
        length,
    }
}

#[tokio::test]
async fn compares_stamps_that_do_not_come_from_files() {
    let temp = tempdir().unwrap();
    let file = temp.path().join("cache.json");
    let (a, b) = (level(1, 123.456), level(2, 0.0));
    let mut cache = Cache::load(&file).await;
    // Any text names a level.
    cache.insert("ftp://example.com/a".into(), a.clone());
    cache.insert("memory:b".into(), b.clone());
    cache.save(&file).await.unwrap();
    // No temporary file is left.
    assert_eq!(fs::read_dir(temp.path()).unwrap().count(), 1);

    let mut cache = Cache::load(&file).await;
    assert_eq!(cache.get("ftp://example.com/a", &a.stamps), Some(&a));
    assert_eq!(cache.get("memory:b", &b.stamps), Some(&b));
    // Another version, one that appeared, a missing stamp, and another level.
    assert_eq!(cache.get("memory:b", &a.stamps), None);
    let mut appeared = b.stamps.clone();
    appeared[1].version = appeared[0].version;
    assert_eq!(cache.get("memory:b", &appeared), None);
    assert_eq!(cache.get("memory:b", &b.stamps[..1]), None);
    assert_eq!(cache.get("memory:c", &b.stamps), None);

    cache.retain(|level| level.starts_with("memory:"));
    cache.save(&file).await.unwrap();
    let cache = Cache::load(&file).await;
    assert_eq!(cache.get("ftp://example.com/a", &a.stamps), None);
    assert_eq!(cache.get("memory:b", &b.stamps), Some(&b));
}

#[tokio::test]
async fn writes_only_changes() {
    let temp = tempdir().unwrap();
    let file = temp.path().join("cache.json");
    let mut cache = Cache::load(&file).await;
    cache.insert("a".into(), level(1, 1.0));
    cache.save(&file).await.unwrap();
    let mut cache = Cache::load(&file).await;
    cache.retain(|_| true);
    fs::remove_file(&file).unwrap();
    cache.save(&file).await.unwrap();
    assert!(!file.exists());
}

#[tokio::test]
async fn a_failed_save_is_tried_again() {
    let temp = tempdir().unwrap();
    let mut cache = Cache::default();
    let level = level(1, 1.0);
    cache.insert("a".into(), level.clone());
    assert!(cache.save(&temp.path().join("missing/cache.json")).await.is_err());
    let file = temp.path().join("cache.json");
    cache.save(&file).await.unwrap();
    assert!(Cache::load(&file).await.get("a", &level.stamps).is_some());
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
    setup.add("songs/a");
    setup.refresh(Scope::New).await;
    let file = setup.path("cache.json");
    let saved = fs::read_to_string(&file).unwrap().replace(r#""length":1.0"#, r#""length":4.0"#);
    fs::write(&file, &saved).unwrap();
    setup.restart();
    setup.refresh(Scope::New).await;
    assert_eq!(setup.level("songs/a").duration, 4.0);

    setup.touch("songs/a/cover");
    setup.restart();
    setup.refresh(Scope::New).await;
    assert_eq!(setup.level("songs/a").duration, 1.0);
}

#[tokio::test]
async fn an_unknown_length_is_0_until_the_file_changes() {
    let mut setup = Setup::new();
    setup.add("songs/a");
    setup.write("songs/a/song", "not audio");
    setup.refresh(Scope::New).await;
    assert_eq!(setup.level("songs/a").duration, 0.0);
    setup.write("songs/a/song", common::wav(2.0));
    setup.restart();
    setup.refresh(Scope::New).await;
    assert_eq!(setup.level("songs/a").duration, 2.0);
}

#[tokio::test]
async fn forgets_levels_that_are_gone() {
    let mut setup = Setup::new();
    setup.add("songs/a");
    setup.add("songs/b");
    setup.refresh(Scope::New).await;
    setup.delete("songs/a").await;
    setup.refresh(setup.folders(&["songs/a"])).await;
    let saved = fs::read_to_string(setup.path("cache.json")).unwrap();
    assert!(!saved.contains("songs/a") && saved.contains("songs/b"), "{saved}");
}
