//! Comparing and loading.

mod common;

use std::fs::{self, Permissions};
use std::os::unix::fs::PermissionsExt;
use std::sync::Arc;

use anyhow::bail;
use common::{INFO, Setup, sha1, wav};
use song_load_rs::info::InfoVersion;
use song_load_rs::{Level, LevelProgress, Scope};

/// How many levels the saved cache has.
fn cached(setup: &Setup) -> usize {
    fs::read_to_string(setup.path("cache.json")).unwrap().matches("hash").count()
}

#[tokio::test]
async fn hashes_a_file_that_difficulties_share_for_each() {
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
    setup.refresh(Scope::New).await;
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
    assert_eq!(setup.loader.progress(), LevelProgress { finished: 2, total: 2 });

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
    for name in ["song", "map", "Info.dat"] {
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

/// As PC SongCore, which hashes the files that exist.
#[tokio::test]
async fn loads_what_it_can_of_a_level_with_missing_files() {
    let mut setup = Setup::new();
    let info = r#"{
        "version": "4.0.1",
        "audio": {"songFilename": "song", "audioDataFilename": "audio"},
        "coverImageFilename": "cover",
        "difficultyBeatmaps": [
            {"beatmapDataFilename": "gone", "lightshowDataFilename": "lights"},
            {"beatmapDataFilename": "map", "lightshowDataFilename": "gone"},
            {"beatmapDataFilename": "", "lightshowDataFilename": "lights"}
        ]
    }"#;
    setup.write("wip/a/Info.dat", info);
    for name in ["map", "lights"] {
        setup.write(&format!("wip/a/{name}"), name);
    }
    setup.write("wip/a/song", wav(1.0));
    setup.refresh(Scope::New).await;
    let level = setup.level("wip/a");
    assert_eq!(level.hash(), sha1(&format!("{info}lightsmaplights")));
    assert_eq!(level.missing, ["cover", "audio", "gone"]);
    assert_eq!(level.info.audio_data_file, None);
    let [map] = &level.info.difficulties[..] else { panic!("only one has a beatmap") };
    assert_eq!((&*map.beatmap, &*map.lightshow), ("map", ""));
    assert!(level.is_unchanged());
    assert!(setup.refresh(Scope::New).await.is_unchanged());

    // Adding a missing file is a change.
    setup.write("wip/a/cover", "");
    assert!(!level.is_unchanged());
    assert_eq!(setup.refresh(Scope::New).await.added.len(), 1);
    assert_eq!(setup.level("wip/a").missing, ["audio", "gone"]);
}

/// Also when only the cache says which files there were.
#[tokio::test]
async fn a_cached_level_keeps_what_is_missing_after_a_restart() {
    let mut setup = Setup::new();
    setup.add("songs/a");
    fs::remove_file(setup.path("songs/a/cover")).unwrap();
    setup.refresh(Scope::New).await;
    let old = setup.level("songs/a");
    assert_eq!(old.missing, ["cover"]);
    setup.restart();
    setup.refresh(Scope::New).await;
    assert_eq!(setup.level("songs/a"), old);

    // An Info.dat that names another file since then still loads.
    setup.write("songs/a/Info.dat", INFO.replace(r#""song""#, r#""song2""#));
    setup.write("songs/a/song2", wav(2.0));
    setup.restart();
    setup.refresh(Scope::New).await;
    assert_eq!(setup.level("songs/a").info.song_file, "song2");
    assert!(!setup.level("songs/a").is_unchanged());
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
    for (scope, sees_change) in [("new", false), ("new and", true), ("folders", true)] {
        let mut setup = Setup::new();
        for name in ["songs/same", "songs/edited", "songs/gone", "wip/edited", "wip/same"] {
            setup.add(name);
        }
        setup.refresh(Scope::New).await;
        let old = setup.library.clone();

        setup.add("songs/added");
        setup.delete("songs/gone");
        for name in ["songs/edited", "wip/edited"] {
            setup.write(&format!("{name}/map"), "edited");
        }
        let scope = match scope {
            "new" => Scope::New,
            "new and" => Scope::NewAnd([setup.path("songs/edited")].into()),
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
async fn a_refresh_without_folders_changes_nothing() {
    let mut setup = Setup::new();
    setup.add("songs/gone");
    setup.add("wip/edited");
    setup.refresh(Scope::New).await;
    setup.delete("songs/gone");
    setup.write("wip/edited/map", "edited");
    setup.add("songs/added");
    let refreshed = setup.refresh(setup.folders(&[])).await;
    assert!(refreshed.is_unchanged());
    assert_eq!(refreshed.library.all().len(), 2);
}

#[tokio::test]
async fn refreshes_only_the_given_folders() {
    let mut setup = Setup::new();
    for name in ["songs/pack/a", "songs/pack/b", "songs/c"] {
        setup.add(name);
    }
    setup.refresh(Scope::New).await;
    setup.delete("songs/pack/a");
    setup.delete("songs/c");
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
    setup.delete("songs/b");
    let refreshed = setup.refresh(setup.folders(&["songs"])).await;
    fs::set_permissions(&pack, Permissions::from_mode(0o755)).unwrap();
    if unreadable {
        assert_eq!(setup.names(&refreshed.removed), ["songs/b"]);
        assert!(Arc::ptr_eq(&old, &setup.level("songs/pack/a")));
        // Its cache entry stays too.
        assert_eq!(cached(&setup), 1);
    }
}

#[tokio::test]
async fn forgets_a_level_that_no_longer_loads() {
    let mut setup = Setup::new();
    setup.add("songs/a");
    setup.refresh(Scope::New).await;
    fs::remove_file(setup.path("songs/a/map")).unwrap();
    let refreshed = setup.refresh(setup.folders(&["songs"])).await;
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
    assert!(setup.refresh(Scope::New).await.is_unchanged());
    // Only the time, so the size is not all that counts.
    setup.touch("wip/a/maps/easy");
    assert_eq!(setup.refresh(Scope::New).await.added.len(), 1);
}

/// The files of a normal level are not looked at, also after a restart. Opening it finds the change.
#[tokio::test]
async fn trusts_the_cache_for_normal_levels_until_they_are_opened() {
    let mut setup = Setup::new();
    setup.add("songs/a");
    setup.add("wip/a");
    setup.refresh(Scope::New).await;
    let old = setup.level("songs/a");
    assert!(old.is_unchanged());
    for name in ["songs/a", "wip/a"] {
        setup.write(&format!("{name}/map"), "edited");
    }

    setup.restart();
    setup.refresh(Scope::New).await;
    assert_eq!(setup.level("songs/a"), old);
    assert_eq!(setup.level("wip/a").hash(), sha1(&format!("{INFO}edited")));

    // What SongCore does when the game opens it.
    assert!(!setup.level("songs/a").is_unchanged());
    let refreshed = setup.refresh(setup.folders(&["songs/a"])).await;
    assert_eq!(setup.names(&refreshed.added), ["songs/a"]);
    let new = setup.level("songs/a");
    assert_eq!(new.hash(), sha1(&format!("{INFO}edited")));
    assert!(new.is_unchanged());

    // Without its Info.dat it is no level, and no file is needed to see that.
    fs::remove_file(setup.path("songs/a/Info.dat")).unwrap();
    assert!(!new.is_unchanged());
    let refreshed = setup.refresh(Scope::New).await;
    assert_eq!(setup.names(&refreshed.removed), ["songs/a"]);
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
        setup.delete(&format!("songs/{step}"));
        setup.write(&format!("songs/{}/map", step + 4), "edited");
        fs::remove_file(setup.path(&format!("wip/{step}/cover"))).unwrap();
        setup.add(&format!("songs/new/{step}"));
        setup.write(&format!("songs/{}/Info.dat", step + 8), "broken");
        let folders = setup.folders(&["songs", "wip"]);
        let scope = match folders {
            Scope::Folders(folders) if step % 2 == 0 => Scope::NewAnd(folders),
            folders => folders,
        };
        setup.refresh(scope).await;
    }
    let stepwise = setup.contents();
    assert_eq!(stepwise.len(), 40 - 4 + 4 - 4);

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
    let a = setup.path("songs/a");
    let (known, roots) = (setup.library.clone(), setup.roots());
    let can_reuse = move |level: &Level| level.path != a;
    let refreshed = setup.loader.refresh(known, &Scope::New, roots, Ok, can_reuse).await.unwrap();
    assert_eq!(setup.names(&refreshed.added), ["songs/a"]);
    assert_eq!(setup.names(&refreshed.removed), ["songs/a"]);
}

#[tokio::test]
async fn a_level_that_cannot_be_created_is_left_out_but_stays_cached() {
    let setup = Setup::new();
    setup.add("songs/a");
    let create = |_: Level| -> anyhow::Result<Level> { bail!("the game cannot play it") };
    let refresh =
        setup.loader.refresh(setup.library.clone(), &Scope::New, setup.roots(), create, |_| true);
    assert!(refresh.await.unwrap().is_unchanged());
    assert_eq!(cached(&setup), 1);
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
    assert_eq!(setup.loader.progress(), LevelProgress { finished: 1, total: 10 });
    assert_eq!(cached(&setup), 1);

    // Nothing starts any more.
    let refresh =
        setup.loader.refresh(setup.library.clone(), &Scope::New, setup.roots(), Ok, |_| true);
    assert!(refresh.await.is_none());
    assert_eq!(setup.loader.progress(), LevelProgress { finished: 0, total: 0 });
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
    assert_eq!(cached(&setup), 1);
}

/// What SongCore's timer does.
#[tokio::test]
async fn refreshes_only_the_wip_folder() {
    let mut setup = Setup::new();
    for name in ["songs/a", "songs/b", "wip/a", "wip/b", "wip/broken"] {
        setup.add(name);
    }
    setup.delete("wip/broken/map");
    let wip = setup.folders(&["wip"]);
    setup.refresh(Scope::New).await;

    let before = setup.library.clone();
    assert!(setup.refresh(wip.clone()).await.is_unchanged());
    assert!(Arc::ptr_eq(&before, &setup.library));

    setup.write("songs/a/map", "not looked at");
    setup.write("wip/a/map", "edited");
    setup.write("wip/broken/map", "fixed");
    setup.add("wip/new");
    setup.delete("wip/b");
    let refreshed = setup.refresh(wip).await;
    assert_eq!(setup.names(&refreshed.added), ["wip/a", "wip/broken", "wip/new"]);
    assert_eq!(setup.names(&refreshed.removed), ["wip/a", "wip/b"]);
    assert_eq!(setup.level("songs/a").id, before.by_path(&setup.path("songs/a")).unwrap().id);
}

#[tokio::test]
async fn deletes_files_and_folders() {
    let setup = Setup::new();
    setup.add("songs/a");
    setup.delete("songs/a");
    assert!(!setup.path("songs/a").exists());
    // Already gone.
    song_load_rs::delete_level("/nonexistent/level".as_ref()).unwrap();
}
