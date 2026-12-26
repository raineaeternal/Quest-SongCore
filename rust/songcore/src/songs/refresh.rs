//! Refreshing the levels and deleting them: `song_load_rs` finds out what changed and
//! loads it, and this tells the game, the progress bar and the mods.

use std::path::PathBuf;
use std::sync::atomic::Ordering::Relaxed;
use std::sync::{Arc, MutexGuard};
use std::time::{Duration, Instant};

use anyhow::{Context, Result};
use log::{error, info, warn};
use quest_hook::libil2cpp::Il2CppString;
use song_load_rs::{RefreshQueue, Refreshed, Requested, Root, Scope, delete_level};
use tokio::task::spawn_blocking;
use tokio::time::sleep;

use super::events::Outcome;
use super::packs::Contents;
use super::{CustomLevel, SongLoader};
use crate::config::CONFIG;
use crate::runtime::assert_main_thread;
use crate::utils::ExceptionText;

/// Between two refreshes of the WIP levels.
const WIP_INTERVAL: Duration = Duration::from_secs(5);

/// Runs once a refresh or deletion ended, on the main thread. If the game has ended
/// already, it runs at once on the caller's.
pub type OnDone = Box<dyn FnOnce(Outcome) + Send>;

/// Who waits for a refresh.
pub(super) enum Waiting {
    /// SongCore itself, for the timer or an opened level. Nobody is told about the refresh,
    /// unless levels changed.
    Quiet,
    Request(OnDone),
    /// Deletes this level first.
    Delete(Arc<CustomLevel>, OnDone),
}

/// What a refresh found. `None` if the game ended.
type Found = Option<(Refreshed<CustomLevel>, Option<Contents>)>;

impl SongLoader {
    fn queue(&self) -> MutexGuard<'_, RefreshQueue<Waiting>> {
        self.queue.lock().expect("the queue lock is never poisoned")
    }

    /// Whether a refresh that somebody asked for is running or queued.
    pub fn is_refreshing(&self) -> bool {
        self.queue().running().is_some_and(is_for_player)
    }

    /// Finds and loads new levels in the background. If a refresh is running, this is
    /// part of the one after it.
    pub fn refresh(self: &Arc<Self>, scope: Scope, done: OnDone) {
        self.request(scope, Waiting::Request(done));
    }

    /// Deletes a level and its files in the background.
    pub fn delete(self: &Arc<Self>, level: Arc<CustomLevel>, done: OnDone) {
        let folder = level.path.clone();
        self.request(Scope::Folders([folder].into()), Waiting::Delete(level, done));
    }

    /// Refreshes `scope` in the background, and tells `waiting` when that is done. Returns at
    /// once, and can be called from any thread.
    ///
    /// Only one refresh runs at a time. Requests that arrive meanwhile become a single one after
    /// it, which covers all their scopes. Once the game has ended, nothing runs, and `waiting`
    /// is told right here that it was cancelled.
    pub(super) fn request(self: &Arc<Self>, scope: Scope, waiting: Waiting) {
        let requested = self.queue().request(scope, waiting);
        match requested {
            Requested::Run(scope) => self.background.spawn(self.clone().run(scope)),
            // The running `run` goes on with it.
            Requested::Queued => {}
            Requested::Cancelled(waiting) => end([waiting], |_| Outcome::Cancelled),
        }
    }

    /// Ends every refresh for good, because the game ends. Main thread.
    pub(super) fn cancel(&self) {
        self.loader.cancel();
        let was_refreshing = self.is_refreshing();
        let waiting = self.queue().cancel();
        if was_refreshing {
            self.events.refresh_ended.invoke(&Outcome::Cancelled);
        }
        end(waiting, |_| Outcome::Cancelled);
    }

    /// Runs `first`, and then what was requested meanwhile, until nothing is left. There is only
    /// one of these at a time, which [`Self::request`] starts. Ends early if the game ends.
    async fn run(self: Arc<Self>, first: Scope) {
        let mut next = Some(first);
        while let Some(scope) = next {
            next = match self.refresh_now(&scope).await {
                Ok(next) => next,
                // A soft restart. `cancel` tells those who wait, and the new game has a
                // loader of its own.
                Err(error) => return info!("Stopped refreshing songs: {error}"),
            }
        }
    }

    /// Runs one refresh, from telling the mods that it starts to committing what it found. If it
    /// fails, that is logged, and those who wait are told.
    ///
    /// Returns the next refresh to run. Fails only if the game ends meanwhile.
    async fn refresh_now(self: &Arc<Self>, scope: &Scope) -> lapiz_rs::Result<Option<Scope>> {
        let found = match self.find_changes(scope).await? {
            Ok(None) => return Ok(None),
            Ok(Some(found)) => Some(found),
            Err(error) => {
                error!("Cannot refresh the songs: {error:#}");
                None
            }
        };
        let songs = self.clone();
        let (next, old) = self.main.run(async move { songs.commit(found) }).await?;
        // Here, because freeing many levels takes long.
        drop(old);
        Ok(next)
    }

    /// Deletes the levels to delete, and loads what changed on disk. The game does not see any of
    /// it before [`Self::commit`].
    ///
    /// The outer error means that the game ended, and the inner one that the refresh failed.
    async fn find_changes(self: &Arc<Self>, scope: &Scope) -> lapiz_rs::Result<Result<Found>> {
        let started = Instant::now();
        let songs = self.clone();
        // What needs the main thread, in one go.
        let (game, deleted) = self
            .main
            .run(async move {
                let deleted = songs.start_refresh();
                (songs.factory.read_game(&songs.characteristics), deleted)
            })
            .await?;
        let game = match game {
            Ok(game) => Arc::new(game),
            Err(error) => return Ok(Err(error)),
        };

        // Before the scan, so that it finds these levels gone.
        let deleting = spawn_blocking(move || {
            for path in deleted {
                info!("Deleting {}", path.display());
                if let Err(error) = delete_level(&path) {
                    warn!("Cannot delete {}: {error}", path.display());
                }
            }
        });
        deleting.await.expect("deleting does not panic");

        // Scan, compare, load and create.
        let library = self.library();
        let is_first = library.is_none();
        let (songs, now) = (self.clone(), game.clone());
        let refreshed = self
            .loader
            .refresh(
                library.unwrap_or_default(),
                scope,
                roots(),
                move |level| songs.factory.create(level, &now),
                move |level| level.is_current(&game),
            )
            .await;
        let Some(refreshed) = refreshed else {
            return Ok(Ok(None));
        };
        // The first refresh publishes the packs even if there are no levels.
        if refreshed.is_unchanged() && !is_first {
            return Ok(Ok(Some((refreshed, None))));
        }

        // Prepare the packs here, so that the commit is short. Without the game's packs, which
        // it may not have yet, the commit does the rest.
        let songs = self.clone();
        let others = self.main.run(async move { songs.packs.list(&songs.model).ok() }).await?;
        let (songs, new) = (self.clone(), refreshed.library.clone());
        let contents = spawn_blocking(move || Contents::new(&new, &songs.packs, others));
        let contents = contents.await.expect("preparing the packs does not panic");
        info!(
            "Loaded {} levels and forgot {} in {:?}, now there are {}",
            refreshed.added.len(),
            refreshed.removed.len(),
            started.elapsed(),
            refreshed.library.all().len(),
        );
        Ok(contents.map(|contents| Some((refreshed, Some(contents)))))
    }

    /// Runs the events before a refresh. Returns the files to delete. Main thread.
    fn start_refresh(&self) -> Vec<PathBuf> {
        let mut deleted = Vec::new();
        let queue = self.queue();
        let waiting = queue.running().unwrap_or_default();
        for waiting in waiting {
            if let Waiting::Delete(level, _) = waiting {
                deleted.push(level.clone());
            }
        }
        let is_for_player = is_for_player(waiting);
        // The events may request a refresh.
        drop(queue);

        if is_for_player {
            self.events.refresh_started.invoke(&());
        }
        let library = self.library().unwrap_or_default();
        // Another level may be there by now.
        deleted.retain(|level| {
            let is_there = library.loaded_from(&level.path).is_some_and(|now| now.id == level.id);
            if !is_there {
                warn!("Not deleting {}, it is not that level any more", level.path.display());
            }
            is_there
        });
        for level in &deleted {
            self.events.level_will_be_deleted.invoke(level);
        }
        // Another one if the level is in a zip.
        deleted.iter().flat_map(|level| [level.path.clone(), level.folder.clone()]).collect()
    }

    /// Gives the levels to the game and the mods, and ends the refresh. `None` if it
    /// failed. Returns the next refresh, and what to free. Main thread.
    fn commit(
        &self,
        found: Option<(Refreshed<CustomLevel>, Option<Contents>)>,
    ) -> (Option<Scope>, impl Send + use<>) {
        // The game ended, and those who waited know it.
        if self.queue().running().is_none() {
            return (None, (found, None));
        }
        let mut old = None;
        if let Some((refreshed, Some(contents))) = &found {
            old = self.replace_library(Some(refreshed.library.clone()));
            let published = self.packs.set(contents, &self.model);
            self.end_publishing(published, refreshed);
        }

        let (waited, next) = self.queue().finish();
        let outcome = if found.is_some() { Outcome::Done } else { Outcome::Failed };
        if is_for_player(&waited) {
            self.events.refresh_ended.invoke(&outcome);
        }
        let library = self.library().unwrap_or_default();
        end(waited, |deleted| match deleted {
            Some(level) if library.loaded_from(&level.path).is_some() => Outcome::Failed,
            _ => outcome,
        });
        (next, (found, old))
    }

    /// Tells the menu and the mods, once the game has the packs. Main thread.
    fn end_publishing(&self, published: Result<()>, change: &Refreshed<CustomLevel>) {
        if let Err(error) = published {
            error!("Cannot update the level packs: {error:#}");
        }
        self.events.library_changed.invoke(change);
    }

    /// Gives the game the packs of mods again, in the next frame. Those that change
    /// until then are part of it.
    pub fn update_mod_packs(self: &Arc<Self>) {
        if self.packs_changed.swap(true, Relaxed) {
            return;
        }
        let songs = self.clone();
        self.main.spawn(async move {
            songs.packs_changed.store(false, Relaxed);
            // The first refresh publishes them otherwise.
            if let Some(library) = songs.library() {
                let change = Refreshed { library, added: Vec::new(), removed: Vec::new() };
                songs.end_publishing(songs.packs.publish(&songs.model), &change);
            }
        });
    }

    /// Refreshes the WIP levels every few seconds, because people edit them outside of
    /// the game. Not while a level is played, where it could drop frames.
    pub(super) async fn refresh_wip_levels(self: Arc<Self>) {
        loop {
            sleep(WIP_INTERVAL).await;
            let songs = self.clone();
            let ticked = self.main.run(async move { songs.refresh_wip_levels_now() }).await;
            match ticked {
                Ok(Ok(())) => {}
                Ok(Err(error)) => {
                    return error!("Stopped looking for changed WIP levels: {error:#}");
                }
                // The game ended.
                Err(_) => return,
            }
        }
    }

    /// Main thread.
    fn refresh_wip_levels_now(self: &Arc<Self>) -> Result<()> {
        if self.library().is_none() || self.queue().running().is_some() || self.is_playing()? {
            return Ok(());
        }
        let wip = roots().into_iter().filter(|root| root.wip).map(|root| root.path).collect();
        self.request(Scope::Folders(wip), Waiting::Quiet);
        Ok(())
    }

    /// Loads `level` again in the background if its files changed, because refreshes do not
    /// check those of normal levels. For when the game opens it.
    pub fn check_opened(self: &Arc<Self>, level: Arc<CustomLevel>) {
        // The timer checks these.
        if level.wip {
            return;
        }
        let songs = self.clone();
        self.background.spawn(async move {
            let path = level.path.clone();
            let unchanged = spawn_blocking(move || level.is_unchanged());
            if unchanged.await.expect("comparing files does not panic") {
                return;
            }
            let main = songs.main.clone();
            let checked = main.run(async move {
                // Replacing levels could drop frames. The next time it is opened will do.
                if !songs.is_playing()? {
                    info!("Loading {} again, because its files changed", path.display());
                    songs.request(Scope::Folders([path].into()), Waiting::Quiet);
                }
                anyhow::Ok(())
            });
            // The outer error means that the game ended.
            if let Ok(Err(error)) = checked.await {
                error!("Cannot check an opened level: {error:#}");
            }
        });
    }

    /// Whether a level is being played. Main thread.
    fn is_playing(&self) -> Result<bool> {
        // The `GameScenesManager` is a Unity object.
        assert_main_thread();
        let mut scenes = self.scenes.as_ref().context("there is no GameScenesManager")?.as_weak();
        scenes.IsSceneInStack(Il2CppString::new("GameCore")).exception_text()
    }
}

/// Whether somebody asked for the refresh, and not only SongCore itself.
fn is_for_player(waiting: &[Waiting]) -> bool {
    waiting.iter().any(|waiting| !matches!(waiting, Waiting::Quiet))
}

/// Tells those who waited. `outcome` gets the level that they deleted.
fn end(waited: impl IntoIterator<Item = Waiting>, outcome: impl Fn(Option<&CustomLevel>) -> Outcome) {
    for waiting in waited {
        match waiting {
            Waiting::Quiet => {}
            Waiting::Request(done) => done(outcome(None)),
            Waiting::Delete(level, done) => done(outcome(Some(&*level))),
        }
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
