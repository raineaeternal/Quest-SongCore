//! Finding, loading and deleting levels asynchronously.
//!
//! The async functions need a Tokio runtime. Disk and CPU work runs on its
//! blocking threads, so awaiting them never holds up another task.

use std::collections::BTreeMap;
use std::fs;
use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};
use std::sync::{Arc, RwLock};

use anyhow::Result;
use log::{error, warn};
use tokio::sync::OnceCell;
use tokio::task::{JoinSet, spawn_blocking};

use crate::cache::{FileCache, SongCache};
use crate::library::{Skipped, find_levels};
use crate::load::Level;

/// How many levels load at once.
const MAX_LOADING: usize = 8;

/// A folder to search for levels.
#[derive(Clone, Debug)]
pub struct Root {
    pub path: PathBuf,
    /// Whether the levels in it are WIP.
    pub wip: bool,
}

/// How far loading is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Progress {
    /// Of `total` levels, `loaded` need no loading.
    Found { loaded: usize, total: usize },
    /// One more level was tried, whether or not it loaded.
    Tried,
}

#[derive(Debug)]
pub struct Loaded {
    pub levels: Vec<Level>,
    /// The levels on disk, including those that were skipped or do not load.
    pub total: usize,
}

/// Loads levels, and remembers the hashes and lengths of their files.
pub struct LevelLoader {
    cache: Arc<RwLock<FileCache>>,
    cache_loaded: OnceCell<()>,
}

/// Runs `work` where it may block.
async fn blocking<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static) -> T {
    spawn_blocking(work)
        .await
        .expect("the work does not panic, and the runtime is never shut down")
}

impl LevelLoader {
    /// The first [`Self::load`] reads `cache_file`.
    pub fn new(cache_file: impl Into<PathBuf>) -> Self {
        LevelLoader {
            cache: Arc::new(RwLock::new(FileCache::new(cache_file))),
            cache_loaded: OnceCell::new(),
        }
    }

    /// Loads the levels in `roots`, except those at a path that `skip` accepts.
    /// Zips are unpacked in `unpack_folder`. Levels that fail are logged and left
    /// out.
    pub async fn load(
        &self,
        roots: Vec<Root>,
        unpack_folder: PathBuf,
        skip: impl Fn(&Path) -> bool,
        progress: impl Fn(Progress),
    ) -> Loaded {
        self.cache_loaded.get_or_init(|| self.load_cache()).await;

        let mut paths = find_all(roots).await;
        let total = paths.len();
        paths.retain(|path, _| !skip(path));
        progress(Progress::Found {
            loaded: total - paths.len(),
            total,
        });

        let cache = self.cache.clone();
        let load = move |path: &Path, wip| Level::load(&cache, &unpack_folder, path, wip);
        let levels = load_all(paths, load, progress).await;
        self.save_cache().await;
        Loaded { levels, total }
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

/// Every level in `roots`, and whether it is WIP. A level in two roots belongs
/// to the first.
async fn find_all(roots: Vec<Root>) -> BTreeMap<PathBuf, bool> {
    // All started before the first is awaited, so the roots are searched at once.
    let searches: Vec<_> = roots
        .into_iter()
        .map(|root| (root.wip, spawn_blocking(move || find_in(&root.path))))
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
    load: impl Fn(&Path, bool) -> Result<T> + Send + Sync + 'static,
    progress: impl Fn(Progress),
) -> Vec<T> {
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
            Ok(level) => levels.push(level),
            Err(error) => warn!("Cannot load {}: {error:#}", path.display()),
        }
    }
}

/// Deletes the files of a level.
pub async fn delete_files(level: &Level) {
    let paths = [level.path.clone(), level.folder.clone()];
    blocking(move || {
        for path in &paths {
            if let Err(error) = remove(path) {
                warn!("Cannot delete {}: {error}", path.display());
            }
        }
    })
    .await;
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

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};
    use std::thread;
    use std::time::Duration;

    use super::*;

    #[tokio::test]
    async fn limits_how_many_levels_load_at_once() {
        static LOADING: AtomicUsize = AtomicUsize::new(0);
        static MOST: AtomicUsize = AtomicUsize::new(0);
        let load = |_: &Path, _| {
            MOST.fetch_max(LOADING.fetch_add(1, SeqCst) + 1, SeqCst);
            thread::sleep(Duration::from_millis(5));
            LOADING.fetch_sub(1, SeqCst);
            Ok(())
        };
        let paths = (0..30).map(|index| (index.to_string().into(), false)).collect();
        // The runtime has one thread, so this also shows that loading leaves it free.
        assert_eq!(load_all(paths, load, |_| {}).await.len(), 30);
        let most = MOST.load(SeqCst);
        assert!((2..=MAX_LOADING).contains(&most), "{most}");
    }
}
