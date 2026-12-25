//! Refreshing the levels: `song_load_rs` finds and loads them, and this tells
//! the game, the progress bar and the mods.

use std::sync::atomic::Ordering::Relaxed;
use std::sync::{Arc, MutexGuard};
use std::time::Instant;

use log::{error, info, warn};
use song_load_rs::Level;
use song_load_rs::loader::{Progress, Root};
use song_load_rs::refresh::{Refresh, RefreshQueue};
use tokio::task::spawn_blocking;

use super::{CustomLevel, SongLoader};
use super::completion::Completion;
use super::events::{SONGS_LOADED, SONGS_WILL_REFRESH};
use crate::config::CONFIG;
use crate::runtime;

impl SongLoader {
    fn refreshes(&self) -> MutexGuard<'_, RefreshQueue<Completion>> {
        self.refreshes.lock().expect("the queue lock is never poisoned")
    }

    /// Whether a refresh is running or queued.
    pub fn are_songs_refreshing(&self) -> bool {
        self.refreshes().running()
    }

    /// Loads new levels in the background, or all of them again if `full`. While
    /// a refresh is running, this queues another.
    pub fn refresh(self: &Arc<Self>, full: bool) -> Completion {
        let completion = Completion::default();
        let refresh = self.refreshes().request(full, completion.clone());
        if let Some(refresh) = refresh {
            runtime::spawn(self.clone().run(refresh));
        }
        completion
    }

    async fn run(self: Arc<Self>, first: Refresh<Completion>) {
        let mut next = Some(first);
        while let Some(refresh) = next {
            if let Err(error) = self.refresh_now(refresh.full).await {
                // A soft restart. The new game has a loader of its own.
                warn!("Stopped refreshing songs: {error}");
            }
            next = self.refreshes().finish();
            for done in refresh.done {
                done.finish();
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

        let unpack_folder = CONFIG
            .read()
            .expect("the config lock is never poisoned")
            .unpack_folder();
        let loaded = self
            .loader
            .load(
                roots(),
                unpack_folder,
                |path| !full && self.levels.contains(path),
                |progress| self.count(progress),
            )
            .await;
        info!(
            "Loaded {} new levels of {} in {:?}",
            loaded.levels.len(),
            loaded.total,
            started.elapsed()
        );

        self.publish(loaded.levels, full).await?;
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

    /// Keeps the new levels, `instead` of the old ones or with them, and gives
    /// them all to the game, then to the mods.
    async fn publish(self: &Arc<Self>, new: Vec<Level>, instead: bool) -> lapiz_rs::Result<()> {
        let songs = self.clone();
        // Would drop frames on the main thread.
        let levels = spawn_blocking(move || {
            let new = songs.create(new);
            if instead {
                songs.levels.replace(new);
            } else {
                songs.levels.add(new);
            }
            let levels = songs.levels.all();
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

    /// Makes the game's objects. Levels that fail are logged and left out.
    fn create(&self, levels: Vec<Level>) -> Vec<Arc<CustomLevel>> {
        let mut created = Vec::with_capacity(levels.len());
        for level in levels {
            let folder = level.folder.clone();
            match self.factory.create(level) {
                Ok(level) => created.push(Arc::new(level)),
                Err(error) => warn!("Cannot use {}: {error:#}", folder.display()),
            }
        }
        created
    }
}

/// The configured folders.
fn roots() -> Vec<Root> {
    let config = CONFIG.read().expect("the config lock is never poisoned");
    let roots = [false, true].into_iter().flat_map(|wip| {
        let paths = config.level_paths(wip).iter();
        paths.map(move |path| Root { path: path.clone(), wip })
    });
    roots.collect()
}
