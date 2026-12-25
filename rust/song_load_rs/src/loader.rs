//! The level loader, which refreshes the library: scan the disk, compare it with the known
//! levels, and load the difference.
//!
//! ```text
//!  roots, Scope                known Library           cache file
//!       │                            │                      │ first refresh only
//!       ▼                            │                      ▼
//!  ┌─────────┐  Found per level  ┌───┴───────────────────────────┐
//!  │  scan   ├──────────────────>│ run, for `threads` levels     │
//!  └────┬────┘                   │ at once                       │
//!       │                        │                               │
//!       │                        │ unchanged ────> keep          │
//!       │                        │ not current ──> create again  │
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
//! "Not current" is what `is_current` says. Only one refresh runs at a time.
//!
//! The async functions need a Tokio runtime. What blocks or takes long runs on its
//! blocking threads, so awaiting them never holds up another task.

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};

use anyhow::Result;
use futures_util::{StreamExt, stream};
use log::{error, warn};
use tokio::sync::Mutex;
use tokio::task::spawn_blocking;
use tokio_util::sync::CancellationToken;

use crate::beatmap::BeatmapSource;
use crate::cache::{Cache, CachedLevel, Stamp};
use crate::level::Level;
use crate::library::Library;
use crate::queue::Scope;
use crate::refresh::Refreshed;
use crate::scan::{Found, Root, scan};

/// How far a refresh is. One number, so that both parts always fit together.
/// 
/// First half: how many levels have finished. 
/// Second half: how many there are in total.
/// finished|total
#[derive(Debug, Default)]
struct Progress(AtomicU64);

impl Progress {
    /// The count of finished levels is in the upper half.
    const ONE: u64 = 1 << 32;

    fn start(&self, total: usize) {
        self.0.store(total as u64 & (Self::ONE - 1), Relaxed);
    }

    fn finish_one(&self) {
        self.0.fetch_add(Self::ONE, Relaxed);
    }

    fn get(&self) -> (usize, usize) {
        let value = self.0.load(Relaxed);
        ((value / Self::ONE) as usize, (value % Self::ONE) as usize)
    }
}

/// Loads levels, and remembers the hashes and lengths of their files.
pub struct LevelLoader {
    cache_file: PathBuf,
    unpack_folder: PathBuf,
    threads: usize,
    /// Locked while a refresh runs, so that only one does.
    state: Mutex<State>,
    progress: Arc<Progress>,
    cancelled: CancellationToken,
}

impl LevelLoader {
    /// The first refresh reads `cache_file`. Zips are unpacked in `unpack_folder`.
    /// `threads` is how many levels or folders to work on at once, each with one thread
    /// at a time.
    pub fn new(cache_file: PathBuf, unpack_folder: PathBuf, threads: usize) -> Self {
        LevelLoader {
            cache_file,
            unpack_folder,
            threads,
            state: Mutex::default(),
            progress: Arc::default(),
            cancelled: CancellationToken::new(),
        }
    }

    /// How many levels the refresh has finished, and how many there are.
    pub fn progress(&self) -> (usize, usize) {
        self.progress.get()
    }

    /// Stops the running refresh and all later ones. Levels that are loading finish,
    /// and are dropped.
    pub fn cancel(&self) {
        self.cancelled.cancel();
    }

    /// Finds out what changed in `roots` since `known`, and loads that. Levels that fail
    /// are logged and left out. Without changes, the library stays `known`. `None` if it was cancelled.
    ///
    /// `create` makes what the caller keeps for a level, on the thread that loaded it.
    /// `is_current` is whether that is still right for a level that did not change. If
    /// not, it is created again.
    pub async fn refresh<T: AsRef<Level> + Send + Sync + 'static>(
        &self,
        known: Arc<Library<T>>,
        scope: &Scope,
        roots: Vec<Root>,
        create: impl Fn(Level) -> Result<T> + Send + Sync + 'static,
        is_current: impl Fn(&T) -> bool + Send + Sync + 'static,
    ) -> Option<Refreshed<T>> {
        // Held until the end, so another refresh waits here.
        // TODO: A slow server would hold up the local levels too, so remote roots need timeouts
        // or a refresh of their own.
        let mut state = self.state.lock().await;
        self.progress.start(0);
        let mut cache = match state.cache.take() {
            Some(cache) => cache,
            None => Arc::new(Cache::load(&self.cache_file).await),
        };

        // Scan. A partial one does not log what it skips, because the WIP timer runs it over
        // and over.
        let folders = scope.folders();
        let scan = scan(&roots, folders, self.threads, &self.cancelled).await;
        if folders.is_none() {
            scan.log_skipped();
        }

        // Compare and load. `run` decides for each level whether it has to be loaded.
        let jobs: Vec<_> = scan
            .levels
            .values()
            .map(|found| LevelJob {
                known: known.loaded_from(&found.path).cloned(),
                check: found.wip || *scope != Scope::New,
                found: found.clone(),
            })
            .collect();
        
        // begin 
        self.progress.start(jobs.len());
        let create = Arc::new(create);
        let is_current = Arc::new(is_current);

        // Each future owns what it uses, because creating a level moves to a blocking thread.
        let load = |job: LevelJob<T>| {
            let source = BeatmapSource::new(&job.found);
            let cache = cache.clone();
            let (create, is_current) = (create.clone(), is_current.clone());
            let progress = self.progress.clone();
            async move {
                let done = self.run(job, source, &cache, create, &*is_current).await;
                progress.finish_one();
                done
            }
        };
        // Cancelling starts no more levels, but lets those that are loading finish.
        let done: Vec<_> = stream::iter(jobs)
            .take_until(self.cancelled.cancelled())
            .map(load)
            .buffer_unordered(self.threads)
            .collect()
            .await;
        let cancelled = self.cancelled.is_cancelled();

        // Merge. Levels that were not scanned, or whose folder could not be read, stay.
        let mut levels: BTreeMap<_, _> = known
            .all()
            .iter()
            .map(|level| (level.as_ref().as_ref().path.clone(), level.clone()))
            .filter(|(path, _)| !scan.is_gone(path))
            .collect();
        // remove stale failures
        state.failed.retain(|path, _| !scan.is_gone(path));
        let new_cache = Arc::make_mut(&mut cache);
        // A cancelled scan may have missed levels that are still there.
        if !cancelled {
            new_cache.retain(|path| !scan.is_gone(Path::new(path)));
        }
        for LevelDone { path, level, cached, stamps } in done {
            // A path that is not UTF-8 is not remembered.
            if let (Some(cached), Some(path)) = (cached, path.to_str()) {
                new_cache.insert(path.to_owned(), cached);
            }
            // handle level result
            match level {
                Ok(level) => {
                    state.failed.remove(&path);
                    levels.insert(path, level);
                }
                Err(error) => {
                    // Only logged again if its files changed.
                    if state.failed.get(&path) != Some(&stamps) {
                        warn!("Cannot load {}: {error:#}", path.display());
                    }
                    levels.remove(&path);
                    state.failed.insert(path, stamps);
                }
            }
        }

        // Also when cancelled, so that the hashes made so far are not lost.
        if let Err(error) = new_cache.save(&self.cache_file).await {
            error!("Cannot save {}: {error}", self.cache_file.display());
        }
        state.cache = Some(cache);
        if cancelled {
            return None;
        }

        // On a blocking thread, because it goes through the whole library.
        let refreshed = spawn_blocking(move || Refreshed::compare(known, levels));
        Some(refreshed.await.expect("making the library does not panic"))
    }

    /// Keeps the known level if it did not change, or else loads it.
    async fn run<T: AsRef<Level> + Send + Sync + 'static>(
        &self,
        job: LevelJob<T>,
        mut source: BeatmapSource,
        cache: &Cache,
        create: Arc<impl Fn(Level) -> Result<T> + Send + Sync + 'static>,
        is_current: impl Fn(&T) -> bool,
    ) -> LevelDone<T> {
        let LevelJob { found, known, check } = job;

        // Compare. Without `check`, a known level counts as unchanged.
        let is_unchanged = match &known {
            Some(known) => {
                let level = known.as_ref().as_ref();
                level.wip == found.wip && (!check || source.is_unchanged(&level.stamps).await)
            }
            None => false,
        };

        // Load, if the files changed. `cached` is `None` if the cache is right already.
        let known = known.filter(|_| is_unchanged);
        let (loaded, cached) = match known {
            // Nothing changed, so keep it.
            Some(known) if is_current(&known) => {
                let stamps = source.into_stamps();
                return LevelDone { path: found.path, level: Ok(known), cached: None, stamps };
            }
            // Only what `create` made is outdated, so the files need not be read again.
            Some(known) => (Ok(known.as_ref().as_ref().clone()), None),
            None => match Level::load(&mut source, &found, cache, &self.unpack_folder).await {
                Ok((level, cached)) => (Ok(level), cached),
                Err(error) => (Err(error), None),
            },
        };

        // Create. If this fails, `cached` is still right, because it is only about the files.
        let level = match loaded {
            Ok(level) => spawn_blocking(move || create(level))
                .await
                .expect("creating does not panic")
                .map(Arc::new),
            Err(error) => Err(error),
        };
        LevelDone { path: found.path, level, cached, stamps: source.into_stamps() }
    }
}

#[derive(Default)]
struct State {
    /// `None` until the first refresh. Not changed while levels load, so the threads
    /// read it without a lock.
    cache: Option<Arc<Cache>>,
    /// The stamps of the levels that did not load. Each is logged once, until its files
    /// change, because WIP levels are refreshed over and over.
    failed: HashMap<PathBuf, Vec<Stamp>>,
}

/// One level to compare and maybe load.
struct LevelJob<T> {
    found: Found,
    known: Option<Arc<T>>,
    /// Whether to look for changes in the known level.
    check: bool,
}

/// What became of a [`LevelJob`].
struct LevelDone<T> {
    path: PathBuf,
    /// The known level if it was kept, or else a new one.
    level: Result<Arc<T>>,
    /// What to remember in the cache.
    cached: Option<CachedLevel>,
    /// The stamps that were taken.
    stamps: Vec<Stamp>,
}
