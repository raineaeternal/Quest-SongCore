//! Refreshing the levels and deleting them: `song_load_rs` finds out what changed and
//! loads it, and this tells the game, the progress bar and the mods.
//!
//! A refresh runs in the background, and goes to the main thread only twice:
//!
//! ```text
//!  background                              main thread, one frame each
//!  ──────────                              ───────────────────────────
//!  request ─> run ─> refresh_once ───────> start_refresh: run the events before it
//!                                                │
//!  find_changes: delete, scan, load,  <──────────┘
//!  create, prepare the packs
//!        └───────────────────────────────> commit: replace the library and the packs,
//!                                                │  run the events after it
//!  free the old library, next refresh <──────────┘
//! ```
//!
//! `main.run` is how a task gets to the main thread, and [`blocking`] is for work that would hold
//! up other tasks. Both are awaited, so the code reads from top to bottom.

use std::path::PathBuf;
use std::sync::atomic::Ordering::Relaxed;
use std::sync::{Arc, MutexGuard};
use std::time::{Duration, Instant};

use anyhow::{Context, Result};
use log::{error, info, warn};
use quest_hook::libil2cpp::Il2CppString;
use song_load_rs::{Library, RefreshQueue, Refreshed, Requested, Root, Scope, delete_level};
use tokio::time::sleep;

use super::events::Outcome;
use super::packs::Contents;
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
    /// SongCore itself, for the timer or an opened level. Nobody is told about the refresh,
    /// unless levels changed.
    Quiet,
    Request(OnDone),
    /// Deletes this level first.
    Delete(Arc<CustomLevel>, OnDone),
}

/// What a refresh found.
struct Found {
    refreshed: Refreshed<CustomLevel>,
    /// What the menu gets. `None` if nothing changed.
    contents: Option<Contents>,
}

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
        // Runs events, which change the UI.
        assert_main_thread();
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
        assert_background_thread();
        let mut next = Some(first);
        while let Some(scope) = next {
            next = match self.refresh_once(&scope).await {
                Ok(next) => next,
                // A soft restart. `cancel` tells those who wait, and the new game has a
                // loader of its own.
                Err(error) => return info!("Stopped refreshing songs: {error}"),
            }
        }
    }

    /// Runs one refresh, and returns the next one to run. If it fails, that is logged, and those
    /// who wait are told. Returns an error only if the game ended.
    async fn refresh_once(self: &Arc<Self>, scope: &Scope) -> lapiz_rs::Result<Option<Scope>> {
        assert_background_thread();
        let songs = self.clone();
        let deleted = self.main.run(async move { songs.start_refresh() }).await?;

        let known = self.library();
        let found = match self.find_changes(scope, known.clone(), deleted).await {
            Ok(Some(found)) => Some(found),
            // Cancelled, because the game ended.
            Ok(None) => return Ok(None),
            Err(error) => {
                error!("Cannot refresh the songs: {error:#}");
                None
            }
        };

        let songs = self.clone();
        let next = self.main.run(async move { songs.commit(found) }).await?;
        // Kept until here, so that the main thread does not have to free thousands of levels.
        drop(known);
        Ok(next)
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
        let is_first = known.is_none();
        let (songs, now) = (self.clone(), game.clone());
        let refreshed = self
            .loader
            .refresh(
                known.unwrap_or_default(),
                scope,
                roots(),
                move |level| songs.factory.create(level, &now),
                move |level| level.is_current(&game),
            )
            .await;
        let Some(refreshed) = refreshed else {
            return Ok(None);
        };
        // The first refresh publishes the packs even if there are no levels.
        if refreshed.is_unchanged() && !is_first {
            return Ok(Some(Found { refreshed, contents: None }));
        }

        // Prepare the packs here, so that the commit is short.
        let (songs, library) = (self.clone(), refreshed.library.clone());
        let contents = blocking(move || {
            // The game may not have its packs yet. The commit does the rest then.
            let others = songs.packs.list(&songs.model).ok();
            Contents::new(&library, &songs.packs, others)
        })
        .await?;
        info!(
            "Loaded {} levels and forgot {} in {:?}, now there are {}",
            refreshed.added.len(),
            refreshed.removed.len(),
            started.elapsed(),
            refreshed.library.all().len(),
        );
        Ok(Some(Found { refreshed, contents: Some(contents) }))
    }

    /// Runs the events before a refresh. Returns the files to delete. Main thread.
    fn start_refresh(&self) -> Vec<PathBuf> {
        // Runs events, which change the UI.
        assert_main_thread();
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
    /// failed. Returns the next refresh. Main thread.
    fn commit(&self, found: Option<Found>) -> Option<Scope> {
        // Changes the packs that the menu reads, and runs events, which change the UI.
        assert_main_thread();
        // The game ended, and those who waited know it.
        if self.queue().running().is_none() {
            return None;
        }
        if let Some(Found { refreshed, contents: Some(contents) }) = &found {
            self.set_library(Some(refreshed.library.clone()));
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
        next
    }

    /// Tells the menu and the mods, once the game has the packs. Main thread.
    fn end_publishing(&self, published: Result<()>, change: &Refreshed<CustomLevel>) {
        // Runs events, which change the UI.
        assert_main_thread();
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
            if self.library().is_none() || self.queue().running().is_some() {
                continue;
            }
            let Some(is_playing) = self.is_playing().await else {
                return info!("Stopped looking for changed WIP levels");
            };
            if !is_playing {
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
