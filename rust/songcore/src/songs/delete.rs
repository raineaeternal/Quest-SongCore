//! Deleting a level and its files.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use log::{info, warn};
use song_load_rs::loader::delete_files;

use super::SongLoader;
use super::completion::Completion;
use super::events::{SONG_DELETED, SONG_WILL_BE_DELETED};
use crate::runtime;

impl SongLoader {
    /// Deletes a level and its files in the background. `path` is where it was
    /// loaded from, or its folder.
    pub fn delete(self: &Arc<Self>, path: PathBuf) -> Completion {
        let completion = Completion::default();
        let (songs, deleted) = (self.clone(), completion.clone());
        runtime::spawn(async move {
            if let Err(error) = songs.delete_now(&path).await {
                warn!("Stopped deleting {}: {error}", path.display());
            }
            deleted.finish();
        });
        completion
    }

    /// Fails if the game ends meanwhile.
    async fn delete_now(&self, path: &Path) -> lapiz_rs::Result<()> {
        let Some(level) = self.levels.by_path(path) else {
            warn!("Cannot delete {}, no level was loaded from it", path.display());
            return Ok(());
        };
        info!("Deleting {}", level.path.display());

        let deleted = level.clone();
        self.main
            .run(async move { SONG_WILL_BE_DELETED.invoke(&deleted) })
            .await?;
        delete_files(&level).await;
        // The level packs keep the level until the next refresh.
        self.levels.remove(&level.path);
        self.main.run(async { SONG_DELETED.invoke(&()) }).await
    }
}
