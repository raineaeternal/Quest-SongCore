//! Comparing, loading, and how often files are accessed.

mod common;

use std::fs::{self, Permissions};
use std::os::unix::fs::PermissionsExt;
use std::sync::Arc;

use anyhow::bail;
use common::{INFO, NAMED, Setup, sha1, wav};
use song_load_rs::Level;
use song_load_rs::disk::Requests;
use song_load_rs::info::InfoVersion;
use song_load_rs::queue::Scope;

/// What a refresh of `scope` with one level requested, without the root's own listing.
async fn requests(setup: &mut Setup, scope: Scope) -> Requests {
    let before = setup.loader.disk().requests();
    let listed_roots = if matches!(scope, Scope::Folders(_)) { 0 } else { setup.roots().len() };
    setup.refresh(scope).await;
    let after = setup.loader.disk().requests();
    Requests {
        lists: after.lists - before.lists - listed_roots,
        lookups: after.lookups - before.lookups,
        opens: after.opens - before.opens,
    }
}

#[tokio::test]
async fn makes_as_few_requests_as_specified() {
    let mut setup = Setup::new();
    setup.add("songs/a");
    let named = NAMED;
    let expected = |lookups, opens| Requests { lists: 1, lookups, opens };

    // Not cached. The cover is not opened.
    assert_eq!(requests(&mut setup, Scope::New).await, expected(named + 1, named));
    // Known.
    assert_eq!(requests(&mut setup, Scope::New).await, expected(0, 0));
    assert_eq!(requests(&mut setup, Scope::Changed).await, expected(named + 1, 0));
    let folder = setup.folders(&["songs/a"]);
    assert_eq!(requests(&mut setup, folder).await, expected(named + 1, 0));
    // Changed. No file is looked up twice, also those that were compared before.
    setup.touch("songs/a/map");
    assert_eq!(requests(&mut setup, Scope::Changed).await, expected(named + 1, named));
    // Cached.
    setup.restart();
    assert_eq!(requests(&mut setup, Scope::New).await, expected(named + 1, 1));
}

#[tokio::test]
async fn opens_a_file_that_difficulties_share_once() {
    let mut setup = Setup::new();
    let info = r#"{
        "version": "4.0.1",
        "audio": {"songFilename": "song", "audioDataFilename": "audio"},
        "coverImageFilename": "cover",
        "difficultyBeatmaps": [
            {"beatmapDataFilename": "map", "lightshowDataFilename": "lights"},
            {"beatmapDataFilename": "map2", "lightshowDataFilename": "lights"},
            {"beatmapDataFilename": "map"}
        ]
    }"#;
    setup.add("songs/a");
    setup.write("songs/a/Info.dat", info);
    for name in ["audio", "lights", "map", "map2"] {
        setup.write(&format!("songs/a/{name}"), name);
    }
    // The Info.dat, song, audio data, two maps and the lights.
    let expected = Requests { lists: 1, lookups: 7, opens: 6 };
    assert_eq!(requests(&mut setup, Scope::New).await, expected);
    let hash = sha1(&format!("{info}audiomaplightsmap2lightsmap"));
    assert_eq!(setup.level("songs/a").hash(), hash);
}

#[tokio::test]
async fn hashes_and_times_like_pc() {
    let mut setup = Setup::new();
    setup.add("songs/a");
    setup.add("wip/b");
    setup.write("songs/a/song", wav(12.5));
    let refreshed = setup.refresh(Scope::New).await;
    assert_eq!(setup.names(&refreshed.added), ["songs/a", "wip/b"]);
    assert!(refreshed.removed.is_empty());
    assert_eq!(setup.loader.progress(), (2, 2));

    let level = setup.level("songs/a");
    assert_eq!(level.id, format!("custom_level_{}", sha1(&format!("{INFO}songs/a"))));
    assert_eq!((level.duration, level.wip, level.info.version), (12.5, false, InfoVersion::V2));
    assert_eq!(level.info_text, INFO);
    let wip = setup.level("wip/b");
    assert_eq!(wip.id, format!("custom_level_{} WIP", sha1(&format!("{INFO}wip/b"))));
    assert_eq!(wip.hash(), sha1(&format!("{INFO}wip/b")));
}

#[tokio::test]
async fn leaves_out_levels_that_are_broken() {
    let mut setup = Setup::new();
    setup.add("songs/good");
    for name in ["song", "cover", "map", "Info.dat"] {
        setup.add(&format!("songs/no-{name}"));
        fs::remove_file(setup.path(&format!("songs/no-{name}/{name}"))).unwrap();
    }
    setup.add("songs/json");
    setup.write("songs/json/Info.dat", &INFO[1..]);
    setup.add("songs/no-difficulties");
    setup.write("songs/no-difficulties/Info.dat", INFO.replace(r#"{"_beatmapFilename": "map"}"#, ""));
    setup.add("songs/no-name");
    setup.write("songs/no-name/Info.dat", INFO.replace(r#""map""#, r#""""#));
    setup.add("songs/not-utf-8");
    setup.write("songs/not-utf-8/Info.dat", [INFO.as_bytes(), b"\xff"].concat());
    let refreshed = setup.refresh(Scope::New).await;
    assert_eq!(setup.names(&refreshed.added), ["songs/good"]);
}

#[tokio::test]
async fn reads_a_byte_order_mark_and_skips_what_the_game_skips() {
    let mut setup = Setup::new();
    setup.add("songs/a");
    let info = INFO.replace(r#"[{"_beatmapFilename""#, r#"[null, {"_beatmapFilename""#);
    let info = format!("\u{feff}{info}");
    setup.write("songs/a/Info.dat", &info);
    setup.refresh(Scope::New).await;
    let level = setup.level("songs/a");
    assert_eq!((&*level.info_text, level.info.difficulties.len()), (&*info, 1));
    assert_eq!(level.hash(), sha1(&format!("{info}songs/a")));
}

/// Each row of the compare table, for each scope.
#[tokio::test]
async fn compares_the_disk_with_the_library() {
    for (scope, sees_change) in [("new", false), ("changed", true), ("folders", true)] {
        let mut setup = Setup::new();
        for name in ["songs/same", "songs/edited", "songs/gone", "wip/edited", "wip/same"] {
            setup.add(name);
        }
        setup.refresh(Scope::New).await;
        let old = setup.library.clone();

        setup.add("songs/added");
        setup.delete("songs/gone").await;
        for name in ["songs/edited", "wip/edited"] {
            setup.write(&format!("{name}/map"), "edited");
        }
        let scope = match scope {
            "new" => Scope::New,
            "changed" => Scope::Changed,
            _ => setup.folders(&["songs", "wip"]),
        };
        let refreshed = setup.refresh(scope).await;
        let (mut added, mut removed) = (vec!["songs/added"], vec!["songs/gone"]);
        if sees_change {
            added.push("songs/edited");
            removed.insert(0, "songs/edited");
        }
        added.push("wip/edited");
        removed.push("wip/edited");
        assert_eq!(setup.names(&refreshed.added), added);
        assert_eq!(setup.names(&refreshed.removed), removed);
        // The rest are the same levels, not equal ones.
        for name in ["songs/same", "wip/same"] {
            let old = old.by_path(&setup.path(name)).unwrap();
            assert!(Arc::ptr_eq(old, &setup.level(name)));
        }
        // The old library still has what it had.
        assert!(old.by_path(&setup.path("songs/gone")).is_some());
    }
}

#[tokio::test]
async fn refreshes_only_the_given_folders() {
    let mut setup = Setup::new();
    for name in ["songs/pack/a", "songs/pack/b", "songs/c"] {
        setup.add(name);
    }
    setup.refresh(Scope::New).await;
    setup.delete("songs/pack/a").await;
    setup.delete("songs/c").await;
    setup.add("songs/pack/d");
    setup.add("songs/e");
    let refreshed = setup.refresh(setup.folders(&["songs/pack/", "outside", "songs/../wip"])).await;
    assert_eq!(setup.names(&refreshed.added), ["songs/pack/d"]);
    assert_eq!(setup.names(&refreshed.removed), ["songs/pack/a"]);
    // A folder that is gone is not an error.
    let refreshed = setup.refresh(setup.folders(&["songs/c", "songs/e"])).await;
    assert_eq!(setup.names(&refreshed.added), ["songs/e"]);
    assert_eq!(setup.names(&refreshed.removed), ["songs/c"]);
}

#[tokio::test]
async fn keeps_levels_in_folders_that_cannot_be_read() {
    let mut setup = Setup::new();
    setup.add("songs/pack/a");
    setup.add("songs/b");
    setup.refresh(Scope::New).await;
    let old = setup.level("songs/pack/a");
    let pack = setup.path("songs/pack");
    fs::set_permissions(&pack, Permissions::from_mode(0)).unwrap();
    // The superuser can read everything.
    let unreadable = fs::read_dir(&pack).is_err();
    setup.delete("songs/b").await;
    let refreshed = setup.refresh(Scope::Changed).await;
    fs::set_permissions(&pack, Permissions::from_mode(0o755)).unwrap();
    if unreadable {
        assert_eq!(setup.names(&refreshed.removed), ["songs/b"]);
        assert!(Arc::ptr_eq(&old, &setup.level("songs/pack/a")));
        // Its cache entry stays too.
        setup.restart();
        assert_eq!(requests(&mut setup, Scope::New).await.opens, 1);
    }
}

#[tokio::test]
async fn forgets_a_level_that_no_longer_loads() {
    let mut setup = Setup::new();
    setup.add("songs/a");
    setup.refresh(Scope::New).await;
    fs::remove_file(setup.path("songs/a/map")).unwrap();
    let refreshed = setup.refresh(Scope::Changed).await;
    assert_eq!(setup.names(&refreshed.removed), ["songs/a"]);
    assert!(setup.library.all().is_empty());
    // A refresh tries again.
    setup.write("songs/a/map", "fixed");
    assert_eq!(setup.refresh(Scope::New).await.added.len(), 1);
}

#[tokio::test]
async fn sees_changes_in_subfolders_and_ignores_other_files() {
    let mut setup = Setup::new();
    setup.add("wip/a");
    setup.write("wip/a/Info.dat", INFO.replace(r#""map""#, r#""maps/easy""#));
    setup.write("wip/a/maps/easy", "easy");
    setup.refresh(Scope::New).await;
    setup.write("wip/a/notes.txt", "not part of the level");
    assert!(setup.refresh(Scope::Changed).await.is_unchanged());
    // Only the time, so the size is not all that counts.
    setup.touch("wip/a/maps/easy");
    assert_eq!(setup.refresh(Scope::New).await.added.len(), 1);
}

/// However the disk got to be as it is, the library is the same as from nothing.
#[tokio::test]
async fn steps_give_the_same_as_loading_from_nothing() {
    let mut setup = Setup::new();
    for index in 0..20 {
        setup.add(&format!("songs/{index}"));
        setup.add(&format!("wip/{index}"));
    }
    setup.refresh(Scope::New).await;
    for step in 0..4 {
        setup.delete(&format!("songs/{step}")).await;
        setup.write(&format!("songs/{}/map", step + 4), "edited");
        fs::remove_file(setup.path(&format!("wip/{step}/cover"))).unwrap();
        setup.add(&format!("songs/new/{step}"));
        setup.write(&format!("songs/{}/Info.dat", step + 8), "broken");
        let scope = if step % 2 == 0 { Scope::Changed } else { setup.folders(&["songs", "wip"]) };
        setup.refresh(scope).await;
    }
    let stepwise = setup.contents();
    assert_eq!(stepwise.len(), 40 - 4 - 4 + 4 - 4);

    for threads in [1, 8] {
        setup.threads = threads;
        // With the cache, and without.
        setup.restart();
        setup.refresh(Scope::New).await;
        assert_eq!(setup.contents(), stepwise);
        fs::remove_file(setup.path("cache.json")).unwrap();
        setup.restart();
        setup.refresh(Scope::New).await;
        assert_eq!(setup.contents(), stepwise);
    }
}

#[tokio::test]
async fn creates_a_kept_level_again_if_it_is_not_current() {
    let mut setup = Setup::new();
    setup.add("songs/a");
    setup.add("songs/b");
    setup.refresh(Scope::New).await;
    let before = setup.loader.disk().requests();
    let a = setup.path("songs/a");
    let (known, roots) = (setup.library.clone(), setup.roots());
    let is_current = move |level: &Level| level.path != a;
    let refreshed = setup.loader.refresh(known, &Scope::New, roots, Ok, is_current).await.unwrap();
    assert_eq!(setup.names(&refreshed.added), ["songs/a"]);
    assert_eq!(setup.names(&refreshed.removed), ["songs/a"]);
    let after = setup.loader.disk().requests();
    assert_eq!((after.lookups, after.opens), (before.lookups, before.opens));
}

#[tokio::test]
async fn a_level_that_cannot_be_created_is_left_out_but_stays_cached() {
    let mut setup = Setup::new();
    setup.add("songs/a");
    let create = |_: Level| -> anyhow::Result<Level> { bail!("the game cannot play it") };
    let refresh =
        setup.loader.refresh(setup.library.clone(), &Scope::New, setup.roots(), create, |_| true);
    assert!(refresh.await.unwrap().is_unchanged());
    // Only the Info.dat.
    assert_eq!(requests(&mut setup, Scope::New).await.opens, 1);
}

#[tokio::test]
async fn cancelling_commits_nothing_but_saves_the_cache() {
    let mut setup = Setup::new();
    for index in 0..10 {
        setup.add(&format!("songs/{index}"));
    }
    setup.threads = 1;
    setup.restart();
    let setup = Arc::new(setup);
    let cancel = setup.clone();
    let create = move |level| {
        cancel.loader.cancel();
        Ok(level)
    };
    let known = setup.library.clone();
    let refresh = setup.loader.refresh(known, &Scope::New, setup.roots(), create, |_: &Level| true);
    assert!(refresh.await.is_none());
    assert_eq!(setup.loader.progress(), (1, 10));
    let saved = fs::read_to_string(setup.path("cache.json")).unwrap();
    assert_eq!(saved.matches("hash").count(), 1);

    // Nothing starts any more.
    let refresh =
        setup.loader.refresh(setup.library.clone(), &Scope::New, setup.roots(), Ok, |_| true);
    let before = setup.loader.disk().requests();
    assert!(refresh.await.is_none());
    assert_eq!(setup.loader.disk().requests(), before);
}

#[tokio::test]
async fn cancelling_a_scan_does_not_forget_the_cache() {
    let mut setup = Setup::new();
    setup.add("songs/a");
    setup.refresh(Scope::New).await;
    setup.restart();
    setup.loader.cancel();
    let refresh =
        setup.loader.refresh(setup.library.clone(), &Scope::New, setup.roots(), Ok, |_| true);
    assert!(refresh.await.is_none());
    setup.restart();
    assert_eq!(requests(&mut setup, Scope::New).await.opens, 1);
}

/// What SongCore's timer does.
#[tokio::test]
async fn refreshes_only_the_wip_folder() {
    let mut setup = Setup::new();
    for name in ["songs/a", "songs/b", "wip/a", "wip/b", "wip/broken"] {
        setup.add(name);
    }
    setup.delete("wip/broken/map").await;
    let wip = setup.folders(&["wip"]);
    setup.refresh(Scope::New).await;

    let before = setup.library.clone();
    assert!(setup.refresh(wip.clone()).await.is_unchanged());
    assert!(Arc::ptr_eq(&before, &setup.library));

    setup.write("songs/a/map", "not looked at");
    setup.write("wip/a/map", "edited");
    setup.write("wip/broken/map", "fixed");
    setup.add("wip/new");
    setup.delete("wip/b").await;
    let refreshed = setup.refresh(wip).await;
    assert_eq!(setup.names(&refreshed.added), ["wip/a", "wip/broken", "wip/new"]);
    assert_eq!(setup.names(&refreshed.removed), ["wip/a", "wip/b"]);
    assert_eq!(setup.level("songs/a").id, before.by_path(&setup.path("songs/a")).unwrap().id);
}

#[tokio::test]
async fn deletes_files_and_folders() {
    let setup = Setup::new();
    setup.add("songs/a");
    setup.delete("songs/a").await;
    assert!(!setup.path("songs/a").exists());
    // Already gone.
    song_load_rs::disk::delete("/nonexistent/level".as_ref()).await.unwrap();
}
