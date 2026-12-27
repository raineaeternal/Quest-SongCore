//! Deleting a level and its files.

use std::fs;
use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};

use log::{info, warn};
use quest_hook::libil2cpp::SafePtr;
use quest_hook::libil2cpp::thread::spawn_attached;

use super::completion::{Completion, Done};
use super::events::{SONG_DELETED, SONG_WILL_BE_DELETED};
use super::host::RuntimeSongLoader;
use super::library::{by_path, write_library};
use crate::bridge::{CSong, sc_song_deleted, sc_song_will_be_deleted};
use crate::main_thread;

/// Deletes a level and its files in the background. `path` is where it was
/// loaded from, or its folder.
pub fn delete(owner: SafePtr<RuntimeSongLoader>, path: PathBuf, done: Done) {
    spawn_attached(move || {
        delete_now(&owner, &path);
        done();
    });
}

/// [`delete`] on the last `RuntimeSongLoader`.
pub fn delete_remembered(path: PathBuf) -> Completion {
    Completion::of("delete a song", |host, done| delete(host.owner, path, done))
}

fn delete_now(owner: &SafePtr<RuntimeSongLoader>, path: &Path) {
    let Some((path, level)) = by_path(path) else {
        warn!(
            "Cannot delete {}, no level was loaded from it",
            path.display()
        );
        return;
    };
    info!("Deleting {}", path.display());

    let deleted = (path.clone(), level.clone());
    main_thread::run_and_wait(move || SONG_WILL_BE_DELETED.invoke(&deleted));
    let song = CSong::new(&path, level.wip, level.object.object.as_gc());
    // SAFETY: `owner`, `path` and `level` outlive both calls.
    unsafe { sc_song_will_be_deleted(owner.as_gc(), &song) };
    for path in [&path, &level.folder] {
        if let Err(error) = remove(path) {
            warn!("Cannot delete {}: {error}", path.display());
        }
    }
    write_library().remove(&path);
    // The C++ level packs keep the level until the next refresh.
    unsafe { sc_song_deleted(owner.as_gc(), &song) };
    main_thread::run_and_wait(|| SONG_DELETED.invoke(&()));
}

/// Deletes a file or folder, if it exists.
fn remove(path: &Path) -> io::Result<()> {
    let removed = fs::symlink_metadata(path).and_then(|metadata| {
        if metadata.is_dir() {
            fs::remove_dir_all(path)
        } else {
            fs::remove_file(path)
        }
    });
    match removed {
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(()),
        removed => removed,
    }
}
