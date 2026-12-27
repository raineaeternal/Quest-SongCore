//! Refreshing the levels and deleting them: `song_load_rs` finds out what changed and
//! loads it, and this tells the game, the progress bar and the mods.
//!
//! A refresh runs in the background, and goes to the main thread only twice:
//!
//! ```text
//!  background                              main thread, one frame each
//!  ──────────                              ───────────────────────────
//!  run_refreshes ─> refresh_once ────────> start_refresh: run the events before it
//!                                                │
//!  find_changes: delete, scan, load,  <──────────┘
//!  create, prepare the packs
//!        └───────────────────────────────> commit: replace the library and the packs,
//!                                                │  run the events after it
//!  free the old library, next refresh <──────────┘
//! ```
//!
//! [`SongLoader::request`] sends what to refresh through a channel to `run_refreshes`, a task that
//! runs as long as the game. While a refresh runs, requests wait in the channel, and then become a
//! single one.
//!
//! `main.run` is how a task gets to the main thread, and [`blocking`] is for work that would hold
//! up other tasks. Both are awaited, so the code reads from top to bottom.

use std::collections::BTreeSet;
use std::mem;
use std::path::PathBuf;
use std::sync::atomic::Ordering::{Acquire, Release};
use std::sync::{Arc, MutexGuard};
use std::time::{Duration, Instant};

use anyhow::{Context, Result};
use log::{error, info, warn};
use quest_hook::libil2cpp::Il2CppString;
use song_load_rs::{Library, Refreshed, Root, Scope, delete_level};
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender};
use tokio::time::sleep;

use super::events::Outcome;
use super::packs::NewPacks;
use super::{CustomLevel, SongLoader};
use crate::config::CONFIG;
use crate::runtime::{assert_background_thread, assert_main_thread, blocking};
use crate::utils::ExceptionText;

/// Between two refreshes of the WIP levels.
const WIP_INTERVAL: Duration = Duration::from_secs(5);

/// Runs once a refresh or deletion ended, on the main thread. If the game has ended
/// already, it runs at once on the caller's.
pub type OnDone = Box<dyn FnOnce(Outcome) + Send>;

/// Who waits for a refresh.
pub(super) enum Waiting {
    /// SongCore itself, for the timer, an opened level or changed packs. Nobody is told about it,
    /// unless levels changed.
    Quiet,
    /// A mod or the player.
    Request(OnDone),
    /// Deletes this level first.
    Delete(Arc<CustomLevel>, OnDone),
}

/// The refreshes that are not done yet.
#[derive(Default)]
pub(super) struct Requests {
    /// What to refresh, for [`SongLoader::run_refreshes`]. `None` before the game starts and after it
    /// ended, when nothing can be refreshed.
    pub(super) scopes: Option<UnboundedSender<Scope>>,
    /// Who waits for each of the `scopes`, in the same order. Not in the channel, because
    /// [`SongLoader::cancel`] has to tell them at once.
    queued: Vec<Waiting>,
    /// Who waits for the running refresh.
    running: Vec<Waiting>,
}

/// What a refresh found.
struct Found {
    /// The new library, and what changed.
    refreshed: Refreshed<CustomLevel>,
    /// What the menu gets. `None` if nothing changed.
    packs: Option<NewPacks>,
}

impl SongLoader {
    /// Do not hold this while running events or callbacks, because they may request a refresh.
    pub(super) fn requests(&self) -> MutexGuard<'_, Requests> {
        self.requests.lock().expect("the requests lock is never poisoned")
    }

    /// Whether a refresh that somebody asked for is running or queued.
    pub fn is_refreshing(&self) -> bool {
        let requests = self.requests();
        is_for_player(&requests.running) || is_for_player(&requests.queued)
    }

    /// Whether no refresh is running or queued, not even a quiet one.
    fn is_idle(&self) -> bool {
        let requests = self.requests();
        requests.running.is_empty() && requests.queued.is_empty()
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
    /// Once the game has ended, nothing runs, and `waiting` is told right here that it was
    /// cancelled.
    pub(super) fn request(self: &Arc<Self>, scope: Scope, waiting: Waiting) {
        let mut requests = self.requests();
        let Some(scopes) = requests.scopes.clone() else {
            // It may request another refresh.
            drop(requests);
            return end([waiting], |_| Outcome::Cancelled);
        };
        // Both under the same lock, so that they have the same order.
        requests.queued.push(waiting);
        // Fails only if the game is ending. `cancel` tells `waiting` then.
        let _ = scopes.send(scope);
    }

    /// Ends every refresh for good, because the game ends. Main thread.
    ///
    /// Lapiz drops the work on [`Self::main`] in the same frame, so no step of a refresh runs there
    /// after this.
    pub(super) fn cancel(&self) {
        // Runs events, which change the UI.
        assert_main_thread();
        self.loader.cancel();
        // This also closes the channel, which ends `run_refreshes`.
        let Requests { running, queued, .. } = mem::take(&mut *self.requests());
        if is_for_player(&running) {
            self.events.refresh_ended.invoke(&Outcome::Cancelled);
        }
        end(running.into_iter().chain(queued), |_| Outcome::Cancelled);
    }

    /// Runs the refreshes that [`Self::request`] sends, one at a time, until the game ends. Each
    /// needs the library of the one before.
    pub(super) async fn run_refreshes(self: Arc<Self>, mut requested: UnboundedReceiver<Scope>) {
        assert_background_thread();
        while let Some(mut scope) = requested.recv().await {
            // What was requested during the last refresh becomes a single one.
            let mut count = 1;
            while let Ok(more) = requested.try_recv() {
                scope = scope.and(more);
                count += 1;
            }
            // A soft restart. `cancel` tells those who wait, and the new game has a loader of
            // its own.
            if let Err(error) = self.refresh_once(&scope, count).await {
                return info!("Stopped refreshing songs: {error}");
            }
        }
    }

    /// Runs one refresh, for the first `count` requests in the queue. If it fails, that is logged,
    /// and those who wait are told. Returns an error only if the game ended.
    async fn refresh_once(self: &Arc<Self>, scope: &Scope, count: usize) -> lapiz_rs::Result<()> {
        assert_background_thread();
        let songs = self.clone();
        let deleted = self.main.run(async move { songs.start_refresh(count) }).await?;

        let known = self.library();
        let found = match self.find_changes(scope, known.clone(), deleted).await {
            Ok(Some(found)) => Some(found),
            // Cancelled, because the game ended.
            Ok(None) => return Ok(()),
            Err(error) => {
                error!("Cannot refresh the songs: {error:#}");
                None
            }
        };

        let songs = self.clone();
        self.main.run(async move { songs.commit(found) }).await?;
        // Kept until here, so that the main thread does not have to free thousands of levels.
        drop(known);
        Ok(())
    }

    /// Deletes the files in `deleted`, and loads what changed on disk since `known`. The game does
    /// not see any of it before [`Self::commit`]. `None` if it was cancelled.
    async fn find_changes(
        self: &Arc<Self>,
        scope: &Scope,
        known: Option<Arc<Library<CustomLevel>>>,
        deleted: Vec<PathBuf>,
    ) -> Result<Option<Found>> {
        // Takes seconds with many levels.
        assert_background_thread();
        let started = Instant::now();
        let game = Arc::new(self.factory.read_game(&self.characteristics)?);

        // Before the scan, so that it finds these levels gone.
        blocking(move || delete_files(&deleted)).await;

        // Scan, compare, load and create.
        let is_fresh_load = known.is_none();
        let songs = self.clone();
        let now = game.clone();
        let refreshed = self
            .loader
            .refresh(
                known.unwrap_or_default(),
                scope,
                roots(),
                move |level| songs.factory.create(level, &now),
                move |level| level.can_reuse(&game),
            )
            .await;
        let Some(refreshed) = refreshed else {
            return Ok(None);
        };
        // The first refresh shows the packs even if there are no levels.
        let packs_changed = self.packs_changed.swap(false, Acquire) || is_fresh_load;
        if refreshed.is_unchanged() && !packs_changed {
            return Ok(Some(Found { refreshed, packs: None }));
        }

        // Prepare the packs here, so that the commit is short.
        let songs = self.clone();
        let library = refreshed.library.clone();
        let packs = blocking(move || songs.packs.prepare(&library, &songs.model)).await?;
        info!(
            "Loaded {} levels and forgot {} in {:?}, now there are {}",
            refreshed.added.len(),
            refreshed.removed.len(),
            started.elapsed(),
            refreshed.library.all().len(),
        );
        Ok(Some(Found { refreshed, packs: Some(packs) }))
    }

    /// Starts a refresh for the first `count` requests in the queue, and runs the events before it.
    /// Returns the files to delete. Main thread.
    fn start_refresh(&self, count: usize) -> Vec<PathBuf> {
        // Runs events, which change the UI.
        assert_main_thread();
        let mut requests = self.requests();
        // `commit` or `cancel` has told those of the last refresh.
        assert!(requests.running.is_empty(), "only one refresh runs at a time");
        // `request` queues who waits before it sends the scope.
        assert!(count <= requests.queued.len(), "every scope has somebody who waits");
        requests.running = requests.queued.drain(..count).collect();
        let mut deleted = Vec::new();
        for waiting in &requests.running {
            if let Waiting::Delete(level, _) = waiting {
                deleted.push(level.clone());
            }
        }
        let is_for_player = is_for_player(&requests.running);
        // The events may request a refresh.
        drop(requests);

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
    /// failed. Main thread.
    fn commit(self: &Arc<Self>, found: Option<Found>) {
        // Changes the packs that the menu reads, and runs events, which change the UI.
        assert_main_thread();

        // Only if something changed. Otherwise the game has everything already.
        match &found {
            Some(found) if let Some(packs) = &found.packs => {
                // Before the packs and events, because hooks and mods look up the new levels in it.
                self.set_library(Some(found.refreshed.library.clone()));
                if !self.packs.show(packs, &self.model) {
                    // The game loaded its packs again meanwhile, so ours are not in them. Another
                    // refresh adds them.
                    self.update_packs();
                }
                // The menu updates its list, and mods what they keep for each level.
                self.events.library_changed.invoke(&found.refreshed);
            }
            _ => (),
        }

        // Tell those who waited, also if nothing changed or it failed.
        let waited = mem::take(&mut self.requests().running);
        let outcome = if found.is_some() { Outcome::Done } else { Outcome::Failed };
        if is_for_player(&waited) {
            self.events.refresh_ended.invoke(&outcome);
        }
        let library = self.library().unwrap_or_default();
        end(waited, |deleted| match deleted {
            // Its files could not be deleted, so it was found again.
            Some(level) if library.loaded_from(&level.path).is_some() => Outcome::Failed,
            _ => outcome,
        });
    }

    /// Shows the packs that mods have now. Any thread.
    pub fn update_packs(self: &Arc<Self>) {
        self.packs_changed.store(true, Release);
        // Without a folder, a refresh only makes the packs.
        self.request(Scope::Folders(BTreeSet::new()), Waiting::Quiet);
    }

    /// Refreshes the WIP levels every few seconds, because people edit them outside of
    /// the game. Not while a level is played, where it could drop frames.
    pub(super) async fn refresh_wip_levels(self: Arc<Self>) {
        loop {
            sleep(WIP_INTERVAL).await;
            // First, because this is what ends the timer with the game.
            let Some(is_playing) = self.is_playing().await else {
                return info!("Stopped looking for changed WIP levels");
            };
            if !is_playing && self.library().is_some() && self.is_idle() {
                let wip = roots().into_iter().filter(|root| root.wip).map(|root| root.path);
                self.request(Scope::Folders(wip.collect()), Waiting::Quiet);
            }
        }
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
            if blocking(move || level.is_unchanged()).await {
                return;
            }
            // Replacing levels could drop frames. The next time it is opened will do.
            if songs.is_playing().await == Some(false) {
                info!("Loading {} again, because its files changed", path.display());
                songs.request(Scope::Folders([path].into()), Waiting::Quiet);
            }
        });
    }

    /// Whether a level is being played. `None` if the game ended, or after logging an error.
    async fn is_playing(self: &Arc<Self>) -> Option<bool> {
        let songs = self.clone();
        let is_playing = self.main.run(async move {
            // The list of scenes changes there, without a lock.
            assert_main_thread();
            let scenes = songs.scenes.as_ref().context("there is no GameScenesManager")?;
            scenes.as_weak().IsSceneInStack(Il2CppString::new("GameCore")).exception_text()
        });
        is_playing
            .await
            .ok()?
            .inspect_err(|error| error!("Cannot tell whether a level is being played: {error:#}"))
            .ok()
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

/// Blocks. What cannot be deleted is logged and stays.
fn delete_files(paths: &[PathBuf]) {
    assert_background_thread();
    for path in paths {
        info!("Deleting {}", path.display());
        if let Err(error) = delete_level(path) {
            warn!("Cannot delete {}: {error}", path.display());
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
