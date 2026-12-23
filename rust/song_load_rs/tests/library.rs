//! Finding levels, looking them up and refreshing them.

use std::fs::{self, Permissions};
use std::os::unix::fs::{PermissionsExt, symlink};
use std::path::{Path, PathBuf};

use song_load_rs::library::{Level, Library, Skipped, find_levels, hash_from_level_id};
use song_load_rs::refresh::{Refresh, RefreshQueue};
use tempfile::tempdir;

fn level(id: &str, folder: &str, wip: bool) -> (PathBuf, Level<u32>) {
    let level = Level {
        id: id.to_owned(),
        folder: folder.into(),
        wip,
        object: 0,
    };
    (folder.into(), level)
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

/// What was found and what was skipped, relative to `root` and sorted.
fn search(root: &Path) -> (Vec<String>, Vec<String>) {
    let name = |path: &Path| path.strip_prefix(root).unwrap().display().to_string();
    let mut skips = Vec::new();
    let found = find_levels(root, &mut |path, reason| {
        let reason = match reason {
            Skipped::NoInfo => "no info",
            Skipped::Unreadable(_) => "unreadable",
        };
        skips.push(format!("{}: {reason}", name(path)));
    })
    .unwrap();
    let mut found: Vec<_> = found.iter().map(|path| name(path)).collect();
    found.sort();
    skips.sort();
    (found, skips)
}

#[test]
fn info_dat_must_be_a_file_with_the_right_name() {
    let temp = tempdir().unwrap();
    let root = temp.path();
    for folder in ["folder/info.dat", "linked", "broken", "upper"] {
        fs::create_dir_all(root.join(folder)).unwrap();
    }
    // The root is never a level.
    fs::write(root.join("info.dat"), "").unwrap();
    symlink(root.join("info.dat"), root.join("linked/Info.dat")).unwrap();
    symlink(root.join("missing"), root.join("broken/info.dat")).unwrap();
    fs::write(root.join("upper/INFO.DAT"), "").unwrap();

    let (found, skips) = search(root);
    // Where the filesystem ignores case, as /sdcard does, any spelling counts.
    if root.join("upper/info.dat").is_file() {
        assert_eq!(found, ["linked", "upper"]);
    } else {
        assert_eq!(found, ["linked"]);
        assert!(skips.contains(&"upper: no info".to_owned()));
    }
    for skip in ["broken: no info", "folder: no info", "folder/info.dat: no info"] {
        assert!(skips.contains(&skip.to_owned()), "{skip} is not in {skips:?}");
    }
}

#[test]
fn does_not_search_symlinked_folders() {
    let (temp, other) = (tempdir().unwrap(), tempdir().unwrap());
    let root = temp.path();
    fs::create_dir(other.path().join("level")).unwrap();
    fs::write(other.path().join("level/info.dat"), "").unwrap();
    symlink(other.path(), root.join("pack")).unwrap();
    symlink(other.path().join("level"), root.join("level")).unwrap();
    // This would never end.
    symlink(root, root.join("loop")).unwrap();

    let (found, skips) = search(root);
    assert_eq!(found, ["level"]);
    assert_eq!(skips, ["loop: no info", "pack: no info"]);
}

#[test]
fn unreadable_folders_do_not_stop_the_search() {
    let temp = tempdir().unwrap();
    let root = temp.path();
    for folder in ["a", "locked", "locked_level", "z"] {
        fs::create_dir(root.join(folder)).unwrap();
        if folder != "locked" {
            fs::write(root.join(folder).join("info.dat"), "").unwrap();
        }
    }
    let set_mode = |folder: &str, mode| {
        fs::set_permissions(root.join(folder), Permissions::from_mode(mode)).unwrap();
    };
    set_mode("locked", 0o000);
    // Its files can be opened, only not listed.
    set_mode("locked_level", 0o100);
    let is_root = fs::read_dir(root.join("locked")).is_ok();
    let (found, skips) = search(root);
    set_mode("locked", 0o700);
    set_mode("locked_level", 0o700);

    assert_eq!(found, ["a", "locked_level", "z"]);
    // Permissions do not stop root.
    if !is_root {
        assert_eq!(
            skips,
            [
                "locked: no info",
                "locked: unreadable",
                "locked_level: unreadable"
            ]
        );
    }
}

/// More folders than are listed at once, nested and side by side.
#[test]
fn finds_every_level_in_a_large_library() {
    let temp = tempdir().unwrap();
    let mut expected = Vec::new();
    for pack in 0..20 {
        for level in 0..20 {
            let name = format!("pack{pack}/deep/level{level}");
            fs::create_dir_all(temp.path().join(&name)).unwrap();
            fs::write(temp.path().join(&name).join("Info.dat"), "").unwrap();
            expected.push(name);
        }
    }
    expected.sort();
    let (found, skips) = search(temp.path());
    assert_eq!(found, expected);
    assert_eq!(skips.len(), 40);
}

#[test]
fn hashes_from_ids() {
    assert_eq!(hash_from_level_id("custom_level_AB"), "AB");
    assert_eq!(hash_from_level_id("custom_level_AB WIP"), "AB");
    assert_eq!(hash_from_level_id("BeatSaber One"), "BeatSaber One");
}

#[test]
fn looks_levels_up() {
    let (zip, mut zipped) = level("custom_level_CD", "/c.zip", false);
    zipped.folder = "/unpacked/c".into();
    let mut library: Library<u32> = [
        level("custom_level_AB WIP", "/a", true),
        level("custom_level_AB", "/b", false),
        (zip, zipped),
    ]
    .into_iter()
    .collect();
    let folder =
        |level: Option<(&Path, &Level<u32>)>| level.map(|(_, level)| level.folder.clone());

    assert_eq!(folder(library.by_id("CUSTOM_LEVEL_ab")), Some("/b".into()));
    // The WIP copy wins, until it is gone.
    assert_eq!(folder(library.by_hash("ab")), Some("/a".into()));
    assert!(library.remove(Path::new("/a")).is_some());
    assert_eq!(folder(library.by_hash("ab")), Some("/b".into()));
    assert!(library.by_id("custom_level_AB WIP").is_none());

    // A zip is found under its own path, not that of its unpacked files.
    for found in [library.by_id("custom_level_cd"), library.by_hash("cd")] {
        assert_eq!(found.unwrap().0, Path::new("/c.zip"));
    }
    // Both of a zip's paths find it, under the zip's own.
    for path in ["/c.zip", "/unpacked/c"] {
        let (key, _) = library.by_path(Path::new(path)).unwrap();
        assert_eq!(key, Path::new("/c.zip"));
    }
    assert!(!library.contains(Path::new("/unpacked/c")));
    assert!(library.by_path(Path::new("/a")).is_none());
}

#[test]
fn lists_wip_levels_last() {
    let library: Library<u32> = [level("a", "/a", true), level("b", "/b", false)]
        .into_iter()
        .collect();
    let paths: Vec<_> = library.iter().map(|(path, _)| path).collect();
    assert_eq!(paths, [Path::new("/b"), Path::new("/a")]);
}

#[test]
fn refreshes_requested_meanwhile_are_merged() {
    let refresh = |full, target, done: &[i32]| {
        Some(Refresh {
            full,
            target,
            done: done.to_vec(),
        })
    };
    let mut queue = RefreshQueue::new();
    assert_eq!(queue.request(false, 'a', 1), refresh(false, 'a', &[1]));
    assert_eq!(queue.request(true, 'b', 2), None);
    assert_eq!(queue.request(false, 'c', 3), None);
    assert_eq!(queue.finish(), refresh(true, 'c', &[2, 3]));
    // That one is now running.
    assert_eq!(queue.request(false, 'd', 4), None);
    assert_eq!(queue.finish(), refresh(false, 'd', &[4]));
    assert_eq!(queue.finish(), None);
    assert_eq!(queue.request(false, 'e', 5), refresh(false, 'e', &[5]));
}
