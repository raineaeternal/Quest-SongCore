//! Which folders are levels.

mod common;

use std::fs;
use std::os::unix::fs::symlink;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};

use common::{INFO, Setup};
use song_load_rs::cache::Stamps;
use song_load_rs::{LevelProgress, Root, Scope};

#[tokio::test]
async fn finds_levels_at_any_depth() {
    let mut setup = Setup::new();
    for name in ["a", "pack/b", "a/nested", "a/autosaves", "a/autosaves/old", "autosaves"] {
        setup.add(&format!("songs/{name}"));
    }
    setup.write("songs/empty/readme.txt", "");
    setup.write("songs/zip.zip", "");
    symlink(setup.path("songs/a"), setup.path("songs/link")).unwrap();
    setup.write("songs/case/INFO.DAT", INFO);
    // A folder is not an Info.dat.
    fs::create_dir_all(setup.path("songs/odd/info.dat")).unwrap();

    let refreshed = setup.refresh(Scope::New).await;
    let found = ["songs/a", "songs/a/autosaves/old", "songs/a/nested", "songs/link", "songs/pack/b"];
    assert_eq!(setup.names(&refreshed.added), found);

    // The same for only some folders.
    let old = setup.contents();
    let refreshed = setup.refresh(setup.folders(&["songs/link", "songs/a", "songs/pack"])).await;
    assert!(refreshed.is_unchanged());
    assert_eq!(setup.contents(), old);
}

#[tokio::test]
async fn a_level_in_two_roots_belongs_to_the_first() {
    let setup = Setup::new();
    setup.add("songs/inner/a");
    // A root is not a level, except in another root.
    setup.add("songs/inner");
    setup.write("songs/Info.dat", INFO);
    let wip = |inner_first: bool| {
        let mut roots = [("songs", false), ("songs/inner", true)]
            .map(|(name, wip)| Root { path: setup.path(name), wip })
            .to_vec();
        if inner_first {
            roots.reverse();
        }
        let refresh = setup.loader.refresh(setup.library.clone(), &Scope::New, roots, Ok, |_| true);
        async {
            let library = refresh.await.unwrap().library;
            library.all().iter().map(|level| (setup.name(&level.path), level.wip)).collect::<Vec<_>>()
        }
    };
    let expected = |inner| [("songs/inner".into(), false), ("songs/inner/a".into(), inner)];
    assert_eq!(wip(false).await, expected(false));
    assert_eq!(wip(true).await, expected(true));
}

/// Whether `wip/a` was loaded with this file.
fn has_stamp(setup: &Setup, file: &str) -> bool {
    matches!(&setup.level("wip/a").stamps, Stamps::Files(files) if files.contains_key(file))
}

#[tokio::test]
async fn follows_symlinked_files_and_prefers_lowercase() {
    let mut setup = Setup::new();
    setup.add("wip/a");
    setup.write("files/info", INFO);
    symlink(setup.path("files/info"), setup.path("wip/a/info.dat")).unwrap();
    setup.refresh(Scope::New).await;
    assert!(has_stamp(&setup, "info.dat"));
    let old = setup.level("wip/a").id.clone();

    // It is the target that counts.
    setup.write("files/info", format!("{INFO} "));
    setup.refresh(Scope::New).await;
    assert_ne!(setup.level("wip/a").id, old);

    fs::remove_file(setup.path("files/info")).unwrap();
    setup.refresh(Scope::New).await;
    assert!(has_stamp(&setup, "Info.dat"));
    assert_eq!(setup.level("wip/a").id, old);
}

#[tokio::test]
async fn loads_a_level_in_two_roots_once() {
    let setup = Setup::new();
    setup.add("songs/inner/a");
    let roots = ["songs", "songs/inner"].map(|name| Root { path: setup.path(name), wip: false });
    let created = Arc::new(AtomicUsize::new(0));
    let count = created.clone();
    let create = move |level| {
        count.fetch_add(1, Relaxed);
        Ok(level)
    };
    let library = setup.library.clone();
    setup.loader.refresh(library, &Scope::New, roots.to_vec(), create, |_| true).await.unwrap();
    assert_eq!(created.load(Relaxed), 1);
    // `inner` turned out not to be a level.
    assert_eq!(setup.loader.progress(), LevelProgress { finished: 1, total: 1 });
}
