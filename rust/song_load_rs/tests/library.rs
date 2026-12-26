//! Looking levels up, and queueing refreshes.

use std::collections::BTreeSet;
use std::path::Path;
use std::sync::Arc;

use beatmap_models::v2;
use song_load_rs::cache::Stamps;
use song_load_rs::{
    Level, LevelDetails, Library, RefreshQueue, Requested, Scope, hash_from_level_id,
};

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
        stamps: Stamps::Files(Default::default()),
    }
}

fn library(levels: impl IntoIterator<Item = Level>) -> Library<Level> {
    Library::new(levels.into_iter().map(Arc::new))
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
    let normal = level("custom_level_AB", "/b", false);
    let library = library([level("custom_level_AB WIP", "/a", true), normal.clone(), zipped]);
    let path = |level: Option<&Arc<Level>>| level.map(|level| level.path.display().to_string());

    assert_eq!(path(library.by_id("CUSTOM_LEVEL_ab")).as_deref(), Some("/b"));
    // The WIP copy wins, if there is one.
    assert_eq!(path(library.by_hash("ab")).as_deref(), Some("/a"));
    let without = Library::new([Arc::new(normal)]);
    assert_eq!(path(without.by_hash("ab")).as_deref(), Some("/b"));
    assert!(without.by_id("custom_level_AB WIP").is_none());
    assert!(without.by_path(Path::new("/a")).is_none());

    // Both of a zip's paths find it.
    for found in ["/c.zip", "/unpacked/c"] {
        assert_eq!(path(library.by_path(Path::new(found))).as_deref(), Some("/c.zip"));
    }
    assert!(library.loaded_from(Path::new("/unpacked/c")).is_none());
}

#[test]
fn finds_paths_however_they_are_spelled() {
    let library = library([level("custom_level_A", "/songs/a", false)]);
    for path in ["/songs/a", "/songs/a/", "/songs//a", "/songs/./a"] {
        assert!(library.by_path(Path::new(path)).is_some(), "{path}");
    }
    assert!(library.by_path(Path::new("/songs/A")).is_none());
}

#[test]
fn sorts_levels_and_keeps_the_last_from_a_path() {
    let library = library([
        level("custom_level_C WIP", "/a", true),
        level("custom_level_B", "/c", false),
        level("custom_level_B", "/b", false),
        level("custom_level_D", "/c", false),
    ]);
    let paths: Vec<_> = library.all().iter().map(|l| l.path.display().to_string()).collect();
    assert_eq!(paths, ["/b", "/c", "/a"]);
    assert_eq!(library.by_hash("d").unwrap().path, Path::new("/c"));
    assert_eq!(library.by_id("custom_level_b").unwrap().path, Path::new("/b"));
}

fn folders(paths: &[&str]) -> Scope {
    Scope::Folders(paths.iter().map(Into::into).collect::<BTreeSet<_>>())
}

fn new_and(paths: &[&str]) -> Scope {
    Scope::NewAnd(paths.iter().map(Into::into).collect())
}

#[test]
fn refreshes_requested_meanwhile_are_merged() {
    let mut queue = RefreshQueue::default();
    assert_eq!(queue.request(Scope::New, 1), Requested::Run(Scope::New));
    assert_eq!(queue.request(folders(&["/a"]), 2), Requested::Queued);
    assert_eq!(queue.request(folders(&["/b"]), 3), Requested::Queued);
    assert_eq!(queue.finish(), (vec![1], Some(folders(&["/a", "/b"]))));
    // That one is now running.
    assert_eq!(queue.running(), Some(&[2, 3][..]));
    assert_eq!(queue.request(Scope::New, 4), Requested::Queued);
    assert_eq!(queue.request(Scope::New, 5), Requested::Queued);
    assert_eq!(queue.finish(), (vec![2, 3], Some(Scope::New)));
    // Only this covers both.
    assert_eq!(queue.request(Scope::New, 6), Requested::Queued);
    assert_eq!(queue.request(folders(&["/a"]), 7), Requested::Queued);
    assert_eq!(queue.finish(), (vec![4, 5], Some(new_and(&["/a"]))));
    assert_eq!(queue.request(folders(&["/b"]), 8), Requested::Queued);
    assert_eq!(queue.request(Scope::New, 9), Requested::Queued);
    assert_eq!(queue.request(folders(&["/c"]), 10), Requested::Queued);
    assert_eq!(queue.finish(), (vec![6, 7], Some(new_and(&["/b", "/c"]))));
    assert_eq!(queue.finish(), (vec![8, 9, 10], None));
    assert_eq!(queue.running(), None);
    assert_eq!(queue.request(Scope::New, 11), Requested::Run(Scope::New));
}

#[test]
fn cancelling_returns_everyone_who_waits() {
    let mut queue = RefreshQueue::default();
    queue.request(Scope::New, 1);
    queue.request(Scope::New, 2);
    assert_eq!(queue.cancel(), [1, 2]);
    assert_eq!(queue.finish(), (vec![], None));
    assert_eq!(queue.request(Scope::New, 3), Requested::Cancelled(3));
    assert_eq!(queue.running(), None);
}
