//! Finding levels, looking them up and refreshing them.

use std::fs;
use std::path::Path;
use std::sync::Arc;

use beatmap_models::v2;
use song_load_rs::Level;
use song_load_rs::details::LevelDetails;
use song_load_rs::library::{Library, Skipped, find_levels, hash_from_level_id};
use song_load_rs::refresh::{Refresh, RefreshQueue};
use tempfile::tempdir;

fn level(id: &str, path: &str, wip: bool) -> Level {
    Level {
        path: path.into(),
        folder: path.into(),
        id: id.to_owned(),
        wip,
        duration: 0.0,
        info: v2::Info::default().into(),
        details: LevelDetails::default(),
        info_text: String::new(),
    }
}

fn library(levels: impl IntoIterator<Item = Level>) -> Library<Level> {
    let library = Library::default();
    library.replace(levels.into_iter().map(Arc::new).collect());
    library
}

/// Zips are not levels while `FIND_ZIPS` is off.
#[test]
fn finds_folders_but_not_zips() {
    let temp = tempdir().unwrap();
    let root = temp.path();
    for file in [
        "a/info.dat",
        "pack/b/Info.dat",
        "pack/c.ZIP",
        "d.zip",
        "a/backup.zip",
        "a/nested/backup.zip",
        "a/autosaves/info.dat",
        "a/autosaves/old/info.dat",
        "notes.txt",
        "empty/readme.txt",
    ] {
        let file = root.join(file);
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(file, "").unwrap();
    }
    std::os::unix::fs::symlink(root.join("a"), root.join("link")).unwrap();

    let mut without_info = Vec::new();
    let mut found = find_levels(root, &mut |path, reason| {
        assert!(matches!(reason, Skipped::NoInfo));
        without_info.push(path.to_owned());
    })
    .unwrap();
    found.sort();
    without_info.sort();
    let paths = |names: &[&str]| names.iter().map(|name| root.join(name)).collect::<Vec<_>>();
    assert_eq!(
        found,
        paths(&["a", "a/autosaves/old", "link", "pack/b"])
    );
    assert_eq!(without_info, paths(&["a/nested", "empty", "pack"]));
    assert!(find_levels(&root.join("missing"), &mut |_, _| {}).is_err());
}

#[test]
fn hashes_from_ids() {
    assert_eq!(hash_from_level_id("custom_level_AB"), "AB");
    assert_eq!(hash_from_level_id("custom_level_AB WIP"), "AB");
    assert_eq!(hash_from_level_id("BeatSaber One"), "BeatSaber One");
}

#[test]
fn looks_levels_up() {
    let zipped = Level {
        folder: "/unpacked/c".into(),
        ..level("custom_level_CD", "/c.zip", false)
    };
    let library = library([
        level("custom_level_AB WIP", "/a", true),
        level("custom_level_AB", "/b", false),
        zipped,
    ]);
    let path = |level: Option<Arc<Level>>| level.map(|level| level.path.display().to_string());

    assert_eq!(path(library.by_id("CUSTOM_LEVEL_ab")).as_deref(), Some("/b"));
    // The WIP copy wins, until it is gone.
    assert_eq!(path(library.by_hash("ab")).as_deref(), Some("/a"));
    library.remove(Path::new("/a"));
    assert_eq!(path(library.by_hash("ab")).as_deref(), Some("/b"));
    assert!(library.by_id("custom_level_AB WIP").is_none());
    assert!(library.by_path(Path::new("/a")).is_none());

    assert_eq!(path(library.by_id("custom_level_cd")).as_deref(), Some("/c.zip"));
    // Both of a zip's paths find it.
    for found in ["/c.zip", "/unpacked/c"] {
        assert_eq!(path(library.by_path(Path::new(found))).as_deref(), Some("/c.zip"));
    }
    assert!(!library.contains(Path::new("/unpacked/c")));
}

#[test]
fn lists_wip_levels_last() {
    let library = library([level("a", "/a", true)]);
    library.add(vec![Arc::new(level("b", "/b", false))]);
    let ids: Vec<_> = library.all().iter().map(|level| level.id.clone()).collect();
    assert_eq!(ids, ["b", "a"]);
}

#[test]
fn refreshes_requested_meanwhile_are_merged() {
    let refresh = |full, done: &[i32]| {
        Some(Refresh {
            full,
            done: done.to_vec(),
        })
    };
    let mut queue = RefreshQueue::new();
    assert_eq!(queue.request(false, 1), refresh(false, &[1]));
    assert_eq!(queue.request(true, 2), None);
    assert_eq!(queue.request(false, 3), None);
    assert_eq!(queue.finish(), refresh(true, &[2, 3]));
    // That one is now running.
    assert_eq!(queue.request(false, 4), None);
    assert_eq!(queue.finish(), refresh(false, &[4]));
    assert_eq!(queue.finish(), None);
    assert_eq!(queue.request(false, 5), refresh(false, &[5]));
}

#[test]
fn finds_paths_however_they_are_spelled() {
    let library = library([level("custom_level_A", "/songs/a", false)]);
    for path in ["/songs/a", "/songs/a/", "/songs//a", "/songs/./a"] {
        assert!(library.contains(Path::new(path)), "{path}");
        assert!(library.by_path(Path::new(path)).is_some(), "{path}");
    }
    assert!(!library.contains(Path::new("/songs/A")));
    library.remove(Path::new("/songs/a/"));
    assert!(library.all().is_empty());
}

#[test]
fn keeps_levels_in_order_and_replaces_those_from_the_same_path() {
    let library = library([
        level("custom_level_C WIP", "/a", true),
        level("custom_level_B", "/c", false),
        level("custom_level_B", "/b", false),
    ]);
    let paths = || library.all().iter().map(|l| l.path.display().to_string()).collect::<Vec<_>>();
    assert_eq!(paths(), ["/b", "/c", "/a"]);
    // Of two levels with one ID, the last by path is found.
    assert_eq!(library.by_id("custom_level_b").unwrap().path, Path::new("/c"));

    library.add(vec![Arc::new(level("custom_level_D", "/c", false))]);
    assert_eq!(paths(), ["/b", "/c", "/a"]);
    assert_eq!(library.by_hash("d").unwrap().path, Path::new("/c"));
    // The other level is found again once the one that hid it is gone.
    assert_eq!(library.by_id("custom_level_b").unwrap().path, Path::new("/b"));
}
