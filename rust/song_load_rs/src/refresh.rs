//! Refreshing the library: scan the disk, compare it with the known levels, and load
//! the difference.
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
use crate::disk::Disk;
use crate::level::Level;
use crate::library::Library;
use crate::queue::Scope;
use crate::scan::{Found, Root, scan};

/// How far a refresh is. One number, so that both parts always fit together.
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

/// A new library, and how it differs from the one before.
#[derive(Debug)]
pub struct Refreshed<T> {
    pub library: Arc<Library<T>>,
    /// Levels that are new, or were loaded again.
    pub added: Vec<Arc<T>>,
    /// Levels that are gone, or were replaced by one in `added`.
    pub removed: Vec<Arc<T>>,
}

impl<T> Refreshed<T> {
    pub fn is_unchanged(&self) -> bool {
        self.added.is_empty() && self.removed.is_empty()
    }
}

/// Loads levels, and remembers the hashes and lengths of their files.
pub struct LevelLoader {
    disk: Arc<Disk>,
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
            disk: Arc::default(),
            cache_file,
            unpack_folder,
            threads,
            state: Mutex::default(),
            progress: Arc::default(),
            cancelled: CancellationToken::new(),
        }
    }

    /// The access to the disk, which counts the requests.
    pub fn disk(&self) -> &Disk {
        &self.disk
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
        let mut state = self.state.lock().await;
        self.progress.start(0);
        let mut cache = match state.cache.take() {
            Some(cache) => cache,
            None => Arc::new(Cache::load(&self.cache_file).await),
        };

        let folders = match scope {
            Scope::Folders(folders) => Some(folders),
            Scope::New | Scope::Changed => None,
        };
        let disk = self.disk.clone();
        let scan = scan(&disk, &roots, folders, self.threads, &self.cancelled).await;
        if folders.is_none() {
            scan.log_skipped();
        }

        let jobs: Vec<_> = scan
            .levels
            .values()
            .map(|found| Job {
                known: known.loaded_from(&found.path).cloned(),
                check: found.wip || *scope != Scope::New,
                found: found.clone(),
            })
            .collect();
        self.progress.start(jobs.len());
        let (create, is_current) = (Arc::new(create), Arc::new(is_current));
        let load = |job: Job<T>| {
            let source = BeatmapSource::new(disk.clone(), &job.found);
            let (cache, unpack_folder) = (cache.clone(), self.unpack_folder.clone());
            let (create, is_current) = (create.clone(), is_current.clone());
            let progress = self.progress.clone();
            async move {
                let done = run(job, source, &cache, &unpack_folder, create, &*is_current).await;
                progress.finish_one();
                done
            }
        };
        let done: Vec<_> = stream::iter(jobs)
            .take_until(self.cancelled.cancelled())
            .map(load)
            .buffer_unordered(self.threads)
            .collect()
            .await;
        let cancelled = self.cancelled.is_cancelled();

        // Levels that were not scanned, or whose folder could not be read, stay.
        let mut levels: BTreeMap<_, _> =
            known.all().iter().map(|level| (level.as_ref().as_ref().path.clone(), level.clone())).collect();
        levels.retain(|path, _| !scan.is_gone(path));
        state.failed.retain(|path, _| !scan.is_gone(path));
        let new_cache = Arc::make_mut(&mut cache);
        if !cancelled {
            new_cache.retain(|path| !scan.is_gone(Path::new(path)));
        }
        let mut added = Vec::new();
        for Done { path, level, cached, stamps } in done {
            // A path that is not UTF-8 is not remembered.
            if let (Some(cached), Some(path)) = (cached, path.to_str()) {
                new_cache.insert(path.to_owned(), cached);
            }
            match level {
                Ok((level, is_new)) => {
                    state.failed.remove(&path);
                    if is_new {
                        added.push(level.clone());
                        levels.insert(path, level);
                    }
                }
                Err(error) => {
                    if state.failed.get(&path) != Some(&stamps) {
                        warn!("Cannot load {}: {error:#}", path.display());
                    }
                    levels.remove(&path);
                    state.failed.insert(path, stamps);
                }
            }
        }

        if let Err(error) = new_cache.save(&self.cache_file).await {
            error!("Cannot save {}: {error}", self.cache_file.display());
        }
        state.cache = Some(cache);
        if cancelled {
            return None;
        }

        let refreshed = spawn_blocking(move || {
            let still_there = |level: &Arc<T>| {
                levels.get(&level.as_ref().as_ref().path).is_some_and(|now| Arc::ptr_eq(now, level))
            };
            let removed: Vec<_> = known.all().iter().filter(|level| !still_there(level)).cloned().collect();
            if added.is_empty() && removed.is_empty() {
                return Refreshed { library: known, added, removed };
            }
            added.sort_by(|a, b| a.as_ref().as_ref().path.cmp(&b.as_ref().as_ref().path));
            Refreshed { removed, added, library: Arc::new(Library::new(levels.into_values())) }
        });
        Some(refreshed.await.expect("making the library does not panic"))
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
struct Job<T> {
    found: Found,
    known: Option<Arc<T>>,
    /// Whether to look for changes in the known level.
    check: bool,
}

/// What became of a [`Job`].
struct Done<T> {
    path: PathBuf,
    /// The level, and whether it is another one than before.
    level: Result<(Arc<T>, bool)>,
    /// What to remember in the cache.
    cached: Option<CachedLevel>,
    /// The stamps that were taken.
    stamps: Vec<Stamp>,
}

/// Keeps the known level if it did not change, or else loads it.
async fn run<T: AsRef<Level> + Send + Sync + 'static>(
    job: Job<T>,
    mut source: BeatmapSource,
    cache: &Cache,
    unpack_folder: &Path,
    create: Arc<impl Fn(Level) -> Result<T> + Send + Sync + 'static>,
    is_current: impl Fn(&T) -> bool,
) -> Done<T> {
    let Job { found, known, check } = job;
    let mut keep = None;
    if let Some(known) = known {
        let level = known.as_ref().as_ref();
        if level.wip == found.wip && (!check || source.is_unchanged(&level.stamps).await) {
            keep = Some(known);
        }
    }

    let mut new_cached = None;
    let level = match keep {
        Some(known) if is_current(&known) => Ok((known, false)),
        keep => {
            let loaded = match keep {
                Some(known) => Ok(known.as_ref().as_ref().clone()),
                None => Level::load(&mut source, &found, cache, unpack_folder).await.map(|(level, new)| {
                    new_cached = new;
                    level
                }),
            };
            match loaded {
                Ok(level) => spawn_blocking(move || create(level))
                    .await
                    .expect("creating does not panic")
                    .map(|level| (Arc::new(level), true)),
                Err(error) => Err(error),
            }
        }
    };
    Done { path: found.path, level, cached: new_cached, stamps: source.into_stamps() }
}
