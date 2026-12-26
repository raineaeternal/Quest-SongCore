//! Looking levels up, and merging scopes.

use std::collections::BTreeSet;
use std::path::Path;
use std::sync::Arc;

use beatmap_models::v2;
use song_load_rs::cache::Stamps;
use song_load_rs::{Level, LevelDetails, Library, Scope, hash_from_level_id};

fn level(id: &str, path: &str, wip: bool) -> Level {
    Level {
        path: path.into(),
        folder: path.into(),
        id: id.to_owned(),
        wip,
        duration: 0.0,
        info: v2::Info::default().into(),
        missing: Vec::new(),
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
fn a_merged_scope_covers_both() {
    let cases = [
        (Scope::New, Scope::New, Scope::New),
        (folders(&["/a"]), folders(&["/b"]), folders(&["/a", "/b"])),
        // Only `NewAnd` covers both.
        (Scope::New, folders(&["/a"]), new_and(&["/a"])),
        (Scope::New, new_and(&["/a"]), new_and(&["/a"])),
        (new_and(&["/a"]), folders(&["/b"]), new_and(&["/a", "/b"])),
        (new_and(&["/a"]), new_and(&["/b"]), new_and(&["/a", "/b"])),
    ];
    for (one, other, both) in cases {
        assert_eq!(one.clone().and(other.clone()), both);
        assert_eq!(other.and(one), both);
    }
}
