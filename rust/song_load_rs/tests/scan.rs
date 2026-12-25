//! Which folders are levels.

mod common;

use std::fs;
use std::os::unix::fs::symlink;

use common::{INFO, Setup};
use song_load_rs::queue::Scope;
use song_load_rs::scan::Root;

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

#[tokio::test]
async fn follows_symlinked_files_and_prefers_lowercase() {
    let mut setup = Setup::new();
    setup.add("wip/a");
    setup.write("files/info", INFO);
    symlink(setup.path("files/info"), setup.path("wip/a/info.dat")).unwrap();
    setup.refresh(Scope::New).await;
    assert_eq!(setup.level("wip/a").stamps[0].name, "info.dat");
    let old = setup.level("wip/a").id.clone();

    // It is the target that counts.
    setup.write("files/info", format!("{INFO} "));
    setup.refresh(Scope::New).await;
    assert_ne!(setup.level("wip/a").id, old);

    fs::remove_file(setup.path("files/info")).unwrap();
    setup.refresh(Scope::New).await;
    assert_eq!(setup.level("wip/a").stamps[0].name, "Info.dat");
    assert_eq!(setup.level("wip/a").id, old);
}
