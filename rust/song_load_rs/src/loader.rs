//! The loaded levels, and loading and deleting them asynchronously.
//!
//! The async functions need a Tokio runtime. Disk and CPU work runs on its
//! blocking threads, so awaiting them never holds up another task.

use std::collections::BTreeMap;
use std::fs;
use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};
use std::sync::{Arc, RwLock, RwLockReadGuard, RwLockWriteGuard};

use anyhow::Result;
use log::{error, warn};
use tokio::sync::OnceCell;
use tokio::task::{JoinSet, spawn_blocking};

use crate::cache::{FileCache, SongCache};
use crate::library::{Level, Library, Skipped, find_levels};

/// How many levels load at once.
const MAX_LOADING: usize = 8;

/// A level and the path it was loaded from.
pub type Located<T> = (PathBuf, Level<T>);

/// A folder to search for levels, and whether those are WIP.
pub type Root = (PathBuf, bool);

/// How far a refresh is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Progress {
    /// Of `total` levels, `loaded` need no loading.
    Found { loaded: usize, total: usize },
    /// One more level was tried, whether or not it loaded.
    Tried,
}

/// What a refresh did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Summary {
    pub loaded: usize,
    /// The levels on disk, including those that do not load.
    pub total: usize,
}

/// The loaded levels, and what is remembered about their files.
pub struct SongLoader<T> {
    library: RwLock<Library<T>>,
    cache: Arc<RwLock<FileCache>>,
    cache_loaded: OnceCell<()>,
}

/// Runs `work` where it may block.
async fn blocking<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static) -> T {
    spawn_blocking(work)
        .await
        .expect("the work does not panic, and the runtime is never shut down")
}

impl<T: Clone + Send + Sync + 'static> SongLoader<T> {
    /// Starts empty. The first refresh reads `cache_file`.
    pub fn new(cache_file: impl Into<PathBuf>) -> Self {
        SongLoader {
            library: RwLock::default(),
            cache: Arc::new(RwLock::new(FileCache::new(cache_file))),
            cache_loaded: OnceCell::new(),
        }
    }

    /// Hashes and lengths by path. Give this to [`crate::load::load`].
    pub fn cache(&self) -> &Arc<RwLock<FileCache>> {
        &self.cache
    }

    // No guard may leave this file. A second read lock on the same thread hangs
    // if a refresh or deletion waits to write.

    fn read(&self) -> RwLockReadGuard<'_, Library<T>> {
        self.library
            .read()
            .expect("the library lock is never poisoned")
    }

    fn write(&self) -> RwLockWriteGuard<'_, Library<T>> {
        self.library
            .write()
            .expect("the library lock is never poisoned")
    }

    /// The loaded levels, with those that are not WIP first.
    pub fn all(&self) -> Vec<Located<T>> {
        self.read().iter().map(to_located).collect()
    }

    /// The level loaded from `path`, or whose files are there.
    pub fn by_path(&self, path: &Path) -> Option<Located<T>> {
        self.read().by_path(path).map(to_located)
    }

    /// Ignores case, as does [`Self::by_hash`].
    pub fn by_id(&self, id: &str) -> Option<Located<T>> {
        self.read().by_id(id).map(to_located)
    }

    pub fn by_hash(&self, hash: &str) -> Option<Located<T>> {
        self.read().by_hash(hash).map(to_located)
    }

    /// Forgets every level, without deleting any files.
    pub fn clear(&self) {
        *self.write() = Library::default();
    }

    /// Finds the levels in `roots` and loads the new ones, or all of them if
    /// `full`. The old levels stay available until the new ones replace them.
    ///
    /// `load` gets a level's path and whether it is WIP. It may block, and runs
    /// on several threads at once. Levels that fail are logged and left out.
    ///
    /// Run one refresh at a time, see [`crate::refresh`].
    pub async fn refresh(
        &self,
        roots: Vec<Root>,
        full: bool,
        load: impl Fn(&Path, bool) -> Result<Level<T>> + Send + Sync + 'static,
        progress: impl Fn(Progress),
    ) -> Summary {
        self.cache_loaded.get_or_init(|| self.load_cache()).await;

        let mut paths = find_all(roots).await;
        let total = paths.len();
        if !full {
            let library = self.read();
            paths.retain(|path, _| !library.contains(path));
        }
        progress(Progress::Found {
            loaded: total - paths.len(),
            total,
        });

        let levels = load_all(paths, load, progress).await;
        let loaded = levels.len();
        if full {
            // Indexed before locking.
            let library = levels.into_iter().collect();
            *self.write() = library;
        } else {
            self.write().extend(levels);
        }
        self.save_cache().await;
        Summary { loaded, total }
    }

    /// Forgets `level` and deletes its files. `path` is where it was loaded from.
    pub async fn delete(&self, path: PathBuf, level: &Level<T>) {
        let folder = level.folder.clone();
        let path = blocking(move || {
            for path in [&path, &folder] {
                if let Err(error) = remove(path) {
                    warn!("Cannot delete {}: {error}", path.display());
                }
            }
            path
        })
        .await;
        self.write().remove(&path);
    }

    /// Reads the cache, or starts a new file if it is missing or damaged.
    async fn load_cache(&self) {
        let cache = self.cache.clone();
        let loaded = blocking(move || {
            cache
                .write()
                .expect("the cache lock is never poisoned")
                .reload_cache()
        })
        .await;
        if let Err(error) = &loaded
            && error.kind() != ErrorKind::NotFound
        {
            error!("Failed to load the song info cache: {error}");
        }
        if !loaded.unwrap_or(false) {
            self.save_cache().await;
        }
    }

    async fn save_cache(&self) {
        let cache = self.cache.clone();
        let saved = blocking(move || {
            cache
                .read()
                .expect("the cache lock is never poisoned")
                .save_cache()
        })
        .await;
        if let Err(error) = saved {
            error!("Failed to save the song info cache: {error}");
        }
    }
}

fn to_located<T: Clone>((path, level): (&Path, &Level<T>)) -> Located<T> {
    (path.to_owned(), level.clone())
}

/// Every level in `roots`, and whether it is WIP. A level in two roots belongs
/// to the first.
async fn find_all(roots: Vec<Root>) -> BTreeMap<PathBuf, bool> {
    // All started before the first is awaited, so the roots are searched at once.
    let searches: Vec<_> = roots
        .into_iter()
        .map(|(root, wip)| (wip, spawn_blocking(move || find_in(&root))))
        .collect();
    let mut levels = BTreeMap::new();
    for (wip, search) in searches {
        for path in search.await.expect("searching does not panic") {
            levels.entry(path).or_insert(wip);
        }
    }
    levels
}

fn find_in(root: &Path) -> Vec<PathBuf> {
    let found = find_levels(root, &mut |path, reason| {
        let reason = match reason {
            Skipped::NoInfo => "it has no info.dat".to_owned(),
            Skipped::Unreadable(error) => error.to_string(),
        };
        warn!("Skipping {}: {reason}", path.display());
    });
    found.unwrap_or_else(|error| {
        warn!("Cannot load songs from {}: {error}", root.display());
        Vec::new()
    })
}

/// Loads the levels, at most [`MAX_LOADING`] at once.
async fn load_all<T: Send + 'static>(
    paths: BTreeMap<PathBuf, bool>,
    load: impl Fn(&Path, bool) -> Result<Level<T>> + Send + Sync + 'static,
    progress: impl Fn(Progress),
) -> Vec<Located<T>> {
    let load = Arc::new(load);
    let mut levels = Vec::with_capacity(paths.len());
    let mut waiting = paths.into_iter();
    let mut loading = JoinSet::new();
    loop {
        for (path, wip) in waiting.by_ref().take(MAX_LOADING - loading.len()) {
            let load = load.clone();
            loading.spawn_blocking(move || {
                let level = load(&path, wip);
                (path, level)
            });
        }
        let Some(tried) = loading.join_next().await else {
            return levels;
        };
        let (path, level) = tried.expect("loading does not panic");
        progress(Progress::Tried);
        match level {
            Ok(level) => levels.push((path, level)),
            Err(error) => warn!("Cannot load {}: {error:#}", path.display()),
        }
    }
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
