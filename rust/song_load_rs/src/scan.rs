//! Finding out which folders are levels, and loading each as soon as it is found.

use std::collections::BTreeSet;
use std::fs;
use std::io::{self, ErrorKind};
use std::mem;
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;

use log::warn;
use tokio_util::sync::CancellationToken;

use crate::beatmap::{BeatmapSource, INFO_NAMES};
use crate::open_folder::{Entry, OpenFolder};
use crate::parallel::run_all;
use crate::progress::Progress;

/// Whether zips are levels. Off until the game can read levels in them without
/// unpacking, and that is tested on a headset.
const FIND_ZIPS: bool = false;

/// A folder to search for levels.
// Always on disk. Levels from a server are downloaded into one, see "Network: a hybrid" in
// docs/song-loading-target.md.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Root {
    pub path: PathBuf,
    /// Whether the levels in it are WIP.
    pub wip: bool,
}

/// A level on disk.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FoundLevel {
    pub path: PathBuf,
    pub wip: bool,
    /// The name of its Info.dat. `None` for a zip, whose contents are not known yet.
    pub info: Option<String>,
}

#[derive(Debug, Default)]
pub struct Scan {
    /// The paths of all levels, also of those that did not load.
    levels: BTreeSet<PathBuf>,
    /// Folders in the roots that are not levels.
    without_info: Vec<PathBuf>,
    /// Folders that exist but could not be listed, so nobody knows what is in them.
    unreadable: Vec<(PathBuf, io::Error)>,
    /// What was scanned. `None` for every root.
    found: Option<BTreeSet<PathBuf>>,
}

impl Scan {
    /// Whether the scan shows that there is no level at `path` any more.
    pub fn is_gone(&self, path: &Path) -> bool {
        if self.levels.contains(path) {
            return false;
        }
        // Looks up the folders that `path` is in, because a request can name many more.
        if let Some(found) = &self.found
            && !path.ancestors().any(|ancestor| found.contains(ancestor))
        {
            return false;
        }
        // Nobody knows what is in these.
        !self.unreadable.iter().any(|(folder, _)| path.starts_with(folder))
    }

    /// Logs every folder without a level.
    pub fn log_skipped(&self) {
        for path in &self.without_info {
            warn!("Skipping {}: it has no info.dat", path.display());
        }
        for (path, error) in &self.unreadable {
            warn!("Cannot list {}: {error}", path.display());
        }
    }
}

/// A folder to list.
struct Folder {
    path: PathBuf,
    /// Whether it is a symlink, whose subfolders are not searched. `None` if that is
    /// not known yet.
    symlink: Option<bool>,
    /// Whether it is in a level. Editors leave zips there, which are not levels.
    in_level: bool,
}

impl Folder {
    /// Whether the progress counts it before it is listed. Folders in levels rarely are levels.
    fn is_expected(&self, roots: &[Root]) -> bool {
        !self.in_level
            && !is_autosaves(&self.path)
            && roots.iter().all(|root| root.path != self.path)
    }
}

/// What was in one folder.
struct Visited<R> {
    /// To search next.
    subfolders: Vec<Folder>,
    /// The levels that it is or has as zips, with what `load` returned.
    levels: Vec<(PathBuf, R)>,
    /// Whether it could be a level, but has no Info.dat.
    without_info: bool,
}

/// Finds every level in `roots`, or only those in `folders`, which can be levels
/// themselves. A level in two roots belongs to the first.
///
/// Calls `load` with each level right after listing its folder, on the same thread, and returns
/// the results. `load` gets the folder still open, and the system may still have the details of the
/// files from the listing.
pub(crate) async fn scan<R: Send + 'static>(
    roots: &[Root],
    folders: Option<&BTreeSet<PathBuf>>,
    threads: usize,
    cancelled: &CancellationToken,
    progress: &Arc<Progress>,
    load: impl Fn(FoundLevel, BeatmapSource) -> R + Send + Sync + 'static,
) -> (Scan, Vec<R>) {
    let folders: Option<BTreeSet<_>> =
        folders.map(|folders| folders.iter().filter_map(|path| in_roots(roots, path)).collect());
    let start = match &folders {
        Some(folders) => folders.clone(),
        None => roots.iter().map(|root| root.path.clone()).collect(),
    };
    let first = start.iter().map(|path| Folder {
        path: path.clone(),
        // A root is always searched.
        symlink: roots.iter().any(|root| root.path == *path).then_some(false),
        in_level: false,
    });
    let mut next: Vec<_> = first.collect();

    let shared = Arc::new((roots.to_vec(), load));
    let mut scan = Scan { found: folders, ..Scan::default() };
    let mut loaded = Vec::new();
    // One depth after the other. Nearly every level is directly in a root.
    while !next.is_empty() {
        progress.expect(next.iter().filter(|folder| folder.is_expected(roots)).count());
        let shared = shared.clone();
        let progress = progress.clone();
        let visits = run_all(mem::take(&mut next), threads, cancelled, move |folder| {
            let (roots, load) = &*shared;
            let visited = visit(roots, &folder, load);
            let levels = visited.as_ref().map_or(0, |visited| visited.levels.len());
            progress.finish(folder.is_expected(roots), levels);
            (folder.path, visited)
        })
        .await;
        for (folder, visited) in visits {
            let visited = match visited {
                Ok(visited) => visited,
                Err(error) => {
                    scan.unreadable.push((folder, error));
                    continue;
                }
            };
            scan.without_info.extend(visited.without_info.then_some(folder));
            for (path, level) in visited.levels {
                scan.levels.insert(path);
                loaded.push(level);
            }
            // One root can be in another, but its levels must load only once.
            let subfolders = visited.subfolders.into_iter();
            next.extend(subfolders.filter(|folder| !start.contains(&folder.path)));
        }
    }
    (scan, loaded)
}

/// Lists a folder, and loads the levels in it. Blocks. A folder that does not exist is empty.
fn visit<R>(
    roots: &[Root],
    folder: &Folder,
    load: impl Fn(FoundLevel, BeatmapSource) -> R,
) -> io::Result<Visited<R>> {
    let path = &folder.path;
    let (opened, entries) = match OpenFolder::open(path) {
        Ok(mut opened) => {
            let entries = opened.list()?;
            (Some(opened), entries)
        }
        Err(error) if matches!(error.kind(), ErrorKind::NotFound | ErrorKind::NotADirectory) => {
            (None, Vec::new())
        }
        Err(error) => return Err(error),
    };

    // The level that it is.
    let is_file = |name: &&str| entries.iter().any(|entry| entry.name == **name && entry.kind.is_file());
    let info = INFO_NAMES.into_iter().find(is_file);
    let root = root_of(roots, path).filter(|_| !is_autosaves(path));
    let mut levels = Vec::new();
    if let (Some(root), Some(info)) = (root, info) {
        let found = FoundLevel { path: path.clone(), wip: root.wip, info: Some(info.to_owned()) };
        let source = BeatmapSource::with_folder(&found, opened);
        levels.push((path.clone(), load(found, source)));
    }
    // Worth a warning. An empty folder is not.
    let without_info = root.is_some() && info.is_none() && !entries.is_empty();

    // The zips and subfolders in it, also in a level.
    let in_level = folder.in_level || info.is_some();
    let mut subfolders = Vec::new();
    for Entry { name, is_symlink, kind } in entries {
        let path = path.join(name);
        if kind.is_dir() {
            subfolders.push(Folder { path, symlink: Some(is_symlink), in_level });
        } else if FIND_ZIPS
            && !in_level
            && path.extension().is_some_and(|extension| extension.eq_ignore_ascii_case("zip"))
            && let Some(root) = root_of(roots, &path)
        {
            let found = FoundLevel { path: path.clone(), wip: root.wip, info: None };
            let source = BeatmapSource::new(&found);
            levels.push((path, load(found, source)));
        }
    }
    // Those of a symlink are not searched. Whether it is one is only looked up if it matters.
    let is_symlink = || fs::symlink_metadata(path).is_ok_and(|folder| folder.is_symlink());
    if !subfolders.is_empty() && folder.symlink.unwrap_or_else(is_symlink) {
        subfolders.clear();
    }
    Ok(Visited { subfolders, levels, without_info })
}

/// Editors' backups are not levels, but are searched.
fn is_autosaves(folder: &Path) -> bool {
    folder.as_os_str().as_encoded_bytes().ends_with(b"autosaves")
}

/// The first root that `path` is in. A root is not in itself.
fn root_of<'a>(roots: &'a [Root], path: &Path) -> Option<&'a Root> {
    roots.iter().find(|root| path != root.path && path.starts_with(&root.path))
}

/// `path` in one spelling. `None` after a warning if it is not in a root.
fn in_roots(roots: &[Root], path: &Path) -> Option<PathBuf> {
    let path: PathBuf = path.components().collect();
    let leaves = path.components().any(|part| part == Component::ParentDir);
    if leaves || !roots.iter().any(|root| path.starts_with(&root.path)) {
        warn!("Not refreshing {}, it is not in a level folder", path.display());
        return None;
    }
    Some(path)
}
