//! Deleting a level and its files.

use std::path::{Path, PathBuf};

use lapiz_rs::task::UnityExecutor;
use log::{info, warn};
use quest_hook::libil2cpp::SafePtr;

use super::completion::{Completion, Done};
use super::events::{SONG_DELETED, SONG_WILL_BE_DELETED};
use super::host::RuntimeSongLoader;
use super::library::{SONGS, by_path};
use crate::bridge::{CSong, sc_song_deleted, sc_song_will_be_deleted};
use crate::runtime;

/// Deletes a level and its files in the background. `path` is where it was
/// loaded from, or its folder.
pub fn delete(owner: SafePtr<RuntimeSongLoader>, path: PathBuf, done: Done) {
    let Some(main) = runtime::main() else {
        warn!("Cannot delete {}, the game has not started", path.display());
        return done();
    };
    runtime::spawn(async move {
        if let Err(error) = delete_now(&main, &owner, &path).await {
            warn!("Stopped deleting {}: {error}", path.display());
        }
        done();
    });
}

/// [`delete`] on the last `RuntimeSongLoader`.
pub fn delete_remembered(path: PathBuf) -> Completion {
    Completion::of("delete a song", |host, done| delete(host.owner, path, done))
}

/// Fails if the game ends meanwhile.
async fn delete_now(
    main: &UnityExecutor,
    owner: &SafePtr<RuntimeSongLoader>,
    path: &Path,
) -> lapiz_rs::Result<()> {
    let Some((path, level)) = by_path(path) else {
        warn!(
            "Cannot delete {}, no level was loaded from it",
            path.display()
        );
        return Ok(());
    };
    info!("Deleting {}", path.display());

    let (deleted, loader) = ((path.clone(), level.clone()), owner.clone());
    main.run(async move {
        SONG_WILL_BE_DELETED.invoke(&deleted);
        let (path, level) = &deleted;
        let song = CSong::new(path, level.wip, level.object.object.as_gc());
        // SAFETY: `loader` and `deleted` outlive the call, on the main thread.
        unsafe { sc_song_will_be_deleted(loader.as_gc(), &song) };
    })
    .await?;

    SONGS.delete(path.clone(), &level).await;

    let loader = owner.clone();
    main.run(async move {
        let song = CSong::new(&path, level.wip, level.object.object.as_gc());
        // The C++ level packs keep the level until the next refresh.
        // SAFETY: as above.
        unsafe { sc_song_deleted(loader.as_gc(), &song) };
        SONG_DELETED.invoke(&());
    })
    .await
}
