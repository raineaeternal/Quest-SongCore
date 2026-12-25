//! Refreshing the levels: `song_load_rs` finds and loads them, and this tells
//! the game, the progress bar and the mods.

use std::path::PathBuf;
use std::sync::atomic::Ordering::Relaxed;
use std::sync::{Arc, MutexGuard};
use std::time::Instant;

use log::{error, info, warn};
use song_load_rs::loader::Progress;
use song_load_rs::refresh::{Refresh, RefreshQueue};
use tokio::task::spawn_blocking;

use super::SongLoader;
use super::completion::{Completion, Done};
use super::events::{SONGS_LOADED, SONGS_WILL_REFRESH};
use crate::config::CONFIG;
use crate::runtime;

impl SongLoader {
    fn refreshes(&self) -> MutexGuard<'_, RefreshQueue<Done>> {
        self.refreshes.lock().expect("the queue lock is never poisoned")
    }

    /// Whether a refresh is running or queued.
    pub fn are_songs_refreshing(&self) -> bool {
        self.refreshes().running()
    }

    /// Loads new levels in the background, or all of them again if `full`. While
    /// a refresh is running, this queues another.
    pub fn refresh(self: &Arc<Self>, full: bool) -> Completion {
        let (completion, done) = Completion::new();
        let refresh = self.refreshes().request(full, done);
        if let Some(refresh) = refresh {
            runtime::spawn(self.clone().run(refresh));
        }
        completion
    }

    async fn run(self: Arc<Self>, first: Refresh<Done>) {
        let mut next = Some(first);
        while let Some(refresh) = next {
            if let Err(error) = self.refresh_now(refresh.full).await {
                // A soft restart. The new game has a loader of its own.
                warn!("Stopped refreshing songs: {error}");
            }
            next = self.refreshes().finish();
            for done in refresh.done {
                done();
            }
        }
    }

    /// Fails if the game ends meanwhile.
    async fn refresh_now(self: &Arc<Self>, full: bool) -> lapiz_rs::Result<()> {
        let started = Instant::now();
        let songs = self.clone();
        self.main
            .run(async move {
                SONGS_WILL_REFRESH.invoke(&());
                songs.loaded.store(false, Relaxed);
                songs.tried.store(0, Relaxed);
            })
            .await?;

        let songs = self.clone();
        let load = move |path: &_, wip| songs.load(path, wip);
        let summary = self
            .library
            .refresh(roots(), full, load, |progress| self.count(progress))
            .await;
        info!(
            "Loaded {} new levels of {} in {:?}",
            summary.loaded,
            summary.total,
            started.elapsed()
        );

        self.publish().await?;
        info!("Refreshed in {:?}", started.elapsed());
        Ok(())
    }

    /// Updates the counts that the progress bar shows.
    fn count(&self, progress: Progress) {
        match progress {
            Progress::Found { loaded, total } => {
                self.total.store(total, Relaxed);
                self.tried.store(loaded, Relaxed);
            }
            Progress::Tried => {
                self.tried.fetch_add(1, Relaxed);
            }
        }
    }

    /// Gives the levels to the game, then to the mods.
    async fn publish(self: &Arc<Self>) -> lapiz_rs::Result<()> {
        let levels = self.all();
        let songs = self.clone();
        // Sorts every level, which would drop frames on the main thread.
        let levels = spawn_blocking(move || {
            if let Err(error) = songs.packs.fill(&levels) {
                error!("Cannot fill the level packs: {error:#}");
            }
            levels
        })
        .await
        .expect("filling the packs does not panic");

        let songs = self.clone();
        self.main
            .run(async move {
                songs.publish_packs();
                SONGS_LOADED.invoke(&levels);
                songs.loaded.store(true, Relaxed);
            })
            .await
    }
}

/// The configured folders, and whether each is for WIP levels.
fn roots() -> Vec<(PathBuf, bool)> {
    let config = CONFIG.read().expect("the config lock is never poisoned");
    [false, true]
        .into_iter()
        .flat_map(|wip| config.level_paths(wip).iter().map(move |path| (path.clone(), wip)))
        .collect()
}
