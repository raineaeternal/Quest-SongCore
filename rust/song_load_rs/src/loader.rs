//! The level loader, which refreshes the library: scan the disk, and compare each level with the
//! known one and load it as soon as it is found.
//!
//! ```text
//!  roots, Scope                known Library           cache file
//!       │                            │                      │ first refresh only
//!       ▼                            │                      ▼
//!  ┌─────────┐  FoundLevel, on   ┌───┴───────────────────────────┐
//!  │  scan   ├──────────────────>│ LevelJob                      │
//!  └────┬────┘  the same thread  │                               │
//!       │                        │ same, unchecked > keep        │
//!       │                        │ not reusable ─> create again  │
//!       │                        │ new, changed ─> load, create  │
//!       │                        └───────────────┬───────────────┘
//!       │ which levels are gone                  │ LevelDone per level
//!       ▼                                        ▼
//!  ┌─────────────────────────────────────────────────────────────┐
//!  │ merge: known levels - gone - failed + created               │
//!  └────┬───────────────────────────────────┬────────────────────┘
//!       ▼                                   ▼
//!  cache file, also if cancelled       Refreshed: the new Library, added, removed.
//!                                      The known Library if nothing changed,
//!                                      and `None` if cancelled.
//! ```
//!
//! `can_reuse` says which levels are "not reusable". Only WIP levels and those in the folders of
//! the scope are checked for changes. The others stay, or load with what the cache has, whatever
//! their files are now. Only one refresh runs at a time.
//!
//! Only [`LevelLoader::refresh`] and the scan are async: they decide what runs, and wait for it.
//! A folder is one blocking job on one of Tokio's threads, from listing it to creating its level,
//! because changing the thread takes longer than most file requests.

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use anyhow::Result;
use log::{error, warn};
use tokio::sync::Mutex;
use tokio::task::spawn_blocking;
use tokio_util::sync::CancellationToken;

use crate::beatmap::BeatmapSource;
use crate::cache::{Cache, CachedLevel, Stamps};
use crate::level::Level;
use crate::library::Library;
use crate::progress::{LevelProgress, Progress};
use crate::refresh::Refreshed;
use crate::scan::{FoundLevel, Root, Scan, scan};
use crate::scope::Scope;

/// Loads levels, and remembers the hashes and lengths of their files.
pub struct LevelLoader {
    cache_file: PathBuf,
    unpack_folder: Arc<Path>,
    threads: usize,
    /// Locked while a refresh runs, so that only one does.
    state: Mutex<State>,
    progress: Arc<Progress>,
    cancelled: CancellationToken,
}

impl LevelLoader {
    /// The first refresh reads `cache_file`. Zips are unpacked in `unpack_folder`.
    /// `threads` is how many folders to work on at once.
    pub fn new(cache_file: PathBuf, unpack_folder: PathBuf, threads: usize) -> Self {
        LevelLoader {
            cache_file,
            unpack_folder: unpack_folder.into(),
            threads,
            state: Mutex::default(),
            progress: Arc::default(),
            cancelled: CancellationToken::new(),
        }
    }

    /// How many levels the refresh has finished, and how many there are. Folders that were not
    /// listed yet count as levels, so the total can still change.
    pub fn progress(&self) -> LevelProgress {
        self.progress.get()
    }

    /// Stops the running refresh and all later ones. Levels that are loading finish,
    /// and are dropped.
    pub fn cancel(&self) {
        self.cancelled.cancel();
    }

    /// Scans the disk, and returns a library that matches it.
    ///
    /// A library holds a `T` for each level. The caller chooses what that is. In the game, it is
    /// `CustomLevel`: the [`Level`] and the game's objects for it.
    ///
    /// - `known`: the library from the last refresh. Its levels are used again if they did not
    ///   change.
    /// - `scope`: which folders to scan, and which levels to check for changed files.
    /// - `roots`: the folders that contain the levels.
    /// - `create`: makes the `T` for a level that was loaded. Runs on several background threads at
    ///   once.
    /// - `can_reuse`: whether to keep the `T` of a level whose files did not change. If it returns
    ///   `false`, `create` makes a new one. The game needs this when a mod registers a characteristic.
    ///
    /// A level that cannot be loaded, or for which `create` fails, is logged and is not in the new
    /// library. If nothing changed, [`Refreshed::library`] is `known` itself.
    ///
    /// Returns `None` if [`Self::cancel`] was called.
    pub async fn refresh<T: AsRef<Level> + Send + Sync + 'static>(
        &self,
        known: Arc<Library<T>>,
        scope: &Scope,
        roots: Vec<Root>,
        create: impl Fn(Level) -> Result<T> + Send + Sync + 'static,
        can_reuse: impl Fn(&T) -> bool + Send + Sync + 'static,
    ) -> Option<Refreshed<T>> {
        // Held until the end, so another refresh waits here.
        // TODO: Download remote levels before this, or a slow server holds up the local ones. See
        // "Network: a hybrid" in docs/song-loading-target.md.
        let mut state = self.state.lock().await;
        self.progress.reset();
        let mut cache = match state.cache.take() {
            Some(cache) => cache,
            None => {
                let file = self.cache_file.clone();
                let cache = spawn_blocking(move || Cache::load(&file));
                Arc::new(cache.await.expect("reading the cache does not panic"))
            }
        };

        // Scan, and compare and load each level as soon as it is found. `load` owns what it uses,
        // because it runs on other threads.
        let load = {
            let known = known.clone();
            let cache = cache.clone();
            let unpack_folder = self.unpack_folder.clone();
            let scope = scope.clone();
            move |found: FoundLevel, source: BeatmapSource| {
                let job = LevelJob {
                    known: known.loaded_from(&found.path).cloned(),
                    check: found.wip || scope.checks(&found.path),
                    found,
                    source,
                };
                job.run(&cache, &unpack_folder, &create, &can_reuse)
            }
        };
        let folders = scope.folders();
        let (scan, done) =
            scan(&roots, folders, self.threads, &self.cancelled, &self.progress, load).await;
        // A partial scan does not log what it skips, because the WIP timer runs it over and over.
        if folders.is_none() {
            scan.log_skipped();
        }
        let cancelled = self.cancelled.is_cancelled();

        // Update what is remembered about the files.
        let new_cache = Arc::get_mut(&mut cache).expect("the scan is done with the cache");
        // A cancelled scan may have missed levels that are still there.
        if !cancelled {
            new_cache.retain(|path| !scan.is_gone(Path::new(path)));
        }
        // remove stale failures
        state.failed.retain(|path, _| !scan.is_gone(path));
        // By path, and `None` for those that failed.
        let mut loaded = Vec::new();
        for LevelDone { path, level, cached, stamps } in done.into_iter().flatten() {
            // A path that is not UTF-8 is not remembered.
            if let (Some(cached), Some(path)) = (cached, path.to_str()) {
                new_cache.insert(path.to_owned(), cached);
            }
            // handle level result
            if let Err(error) = &level {
                // Only logged again if its files changed.
                let is_logged = stamps.is_some() && state.failed.get(&path) == stamps.as_ref();
                if !is_logged {
                    warn!("Cannot load {}: {error:#}", path.display());
                }
                if let Some(stamps) = stamps {
                    state.failed.insert(path.clone(), stamps);
                }
            } else {
                state.failed.remove(&path);
            }
            loaded.push((path, level.ok()));
        }

        // Save the cache and make the library, at the same time. If cancelled, only the cache, so
        // that the hashes made so far are not lost.
        let file = self.cache_file.clone();
        let saving = spawn_blocking(move || {
            let new_cache = Arc::get_mut(&mut cache).expect("the scan is done with the cache");
            if let Err(error) = new_cache.save(&file) {
                error!("Cannot save {}: {error}", file.display());
            }
            cache
        });
        let refreshed =
            (!cancelled).then(|| spawn_blocking(move || merge(known, &scan, loaded)));
        state.cache = Some(saving.await.expect("saving the cache does not panic"));
        Some(refreshed?.await.expect("making the library does not panic"))
    }
}

#[derive(Default)]
struct State {
    /// `None` until the first refresh. Not changed while levels load, so the threads
    /// read it without a lock.
    cache: Option<Arc<Cache>>,
    /// The stamps of the levels that did not load. Each is logged once, until its files
    /// change, because WIP levels are refreshed over and over.
    failed: HashMap<PathBuf, Stamps>,
}

/// One level to compare and maybe load.
struct LevelJob<T> {
    found: FoundLevel,
    source: BeatmapSource,
    known: Option<Arc<T>>,
    /// Whether to look for changes in the level's files.
    check: bool,
}

impl<T: AsRef<Level>> LevelJob<T> {
    /// Loads the level, or returns `None` if the known one did not change and stays. Blocks.
    fn run(
        self,
        cache: &Cache,
        unpack_folder: &Path,
        create: impl Fn(Level) -> Result<T>,
        can_reuse: impl Fn(&T) -> bool,
    ) -> Option<LevelDone<T>> {
        let LevelJob { found, mut source, known, check } = self;

        // Compare. Without `check`, a known level counts as unchanged.
        let unchanged = known.filter(|known| {
            let level = T::as_ref(known);
            level.wip == found.wip && (!check || level.is_unchanged_in(&mut source))
        });

        // Load, if the files changed. `cached` is `None` if the cache is right already.
        let (loaded, cached) = match unchanged {
            // Nothing changed, so keep it.
            Some(known) if can_reuse(&known) => return None,
            // Only what `create` made is outdated, so the files need not be read again.
            Some(known) => (Ok(T::as_ref(&known).clone()), None),
            None => match Level::load(&mut source, &found, cache, unpack_folder, check) {
                Ok((level, cached)) => (Ok(level), cached),
                Err(error) => (Err(error), None),
            },
        };

        // Create. If this fails, `cached` is still right, because it is only about the files.
        let level = loaded.and_then(create).map(Arc::new);
        Some(LevelDone { path: found.path, level, cached, stamps: source.into_stamps() })
    }
}

/// What became of a [`LevelJob`] that loaded its level.
struct LevelDone<T> {
    path: PathBuf,
    level: Result<Arc<T>>,
    /// What to remember in the cache.
    cached: Option<CachedLevel>,
    /// The stamps that were taken. `None` for a zip that was gone before that.
    stamps: Option<Stamps>,
}

/// The new library: the known levels without those that are gone or failed, and with those that
/// were loaded. Levels that were not scanned, or whose folder could not be read, stay.
fn merge<T: AsRef<Level>>(
    known: Arc<Library<T>>,
    scan: &Scan,
    loaded: Vec<(PathBuf, Option<Arc<T>>)>,
) -> Refreshed<T> {
    let kept = known.all().iter().filter(|level| !scan.is_gone(&T::as_ref(level).path));
    let mut levels: BTreeMap<_, _> =
        kept.map(|level| (T::as_ref(level).path.clone(), level.clone())).collect();
    for (path, level) in loaded {
        match level {
            Some(level) => levels.insert(path, level),
            None => levels.remove(&path),
        };
    }
    Refreshed::compare(known, levels)
}
