//! Finding out which folders are levels.

use std::collections::{BTreeMap, BTreeSet};
use std::ffi::OsString;
use std::io::{self, ErrorKind};
use std::path::{Component, Path, PathBuf};

use futures_util::{StreamExt, stream};
use log::warn;
use tokio::fs;
use tokio_util::sync::CancellationToken;

/// Whether zips are levels. Off until the game can read levels in them without
/// unpacking, and that is tested on a headset.
const FIND_ZIPS: bool = false;

/// A folder to search for levels.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Root {
    pub path: PathBuf,
    /// Whether the levels in it are WIP.
    pub wip: bool,
}

/// A level on disk.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Found {
    pub path: PathBuf,
    pub wip: bool,
    /// The name of its Info.dat. `None` for a zip, whose contents are not known yet.
    pub info: Option<String>,
    /// The names of the files directly in it, with the Info.dat. Empty for a zip.
    pub files: Vec<String>,
}

#[derive(Debug, Default)]
pub struct Scan {
    /// By path.
    pub levels: BTreeMap<PathBuf, Found>,
    /// Folders in the roots that are not levels.
    without_info: Vec<PathBuf>,
    /// Folders that exist but could not be listed, so nobody knows what is in them.
    unreadable: Vec<(PathBuf, io::Error)>,
    /// What was scanned. `None` for every root.
    folders: Option<Vec<PathBuf>>,
}

impl Scan {
    /// Whether the scan shows that there is no level at `path` any more.
    pub fn is_gone(&self, path: &Path) -> bool {
        let scanned = self
            .folders
            .as_ref()
            .is_none_or(|folders| folders.iter().any(|folder| path.starts_with(folder)));
        let unknown = || self.unreadable.iter().any(|(folder, _)| path.starts_with(folder));
        scanned && !self.levels.contains_key(path) && !unknown()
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

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    File,
    Folder,
    /// To either.
    Symlink,
}

/// Something in a folder.
struct Entry {
    name: OsString,
    kind: Kind,
}

/// What listing one folder showed.
struct Visited {
    folder: PathBuf,
    /// Whether it could be a level, but has no Info.dat.
    without_info: bool,
    levels: io::Result<Vec<Found>>,
}

/// Finds every level in `roots`, or only those in `folders`, which can be levels
/// themselves. A level in two roots belongs to the first.
pub(crate) async fn scan(
    roots: &[Root],
    folders: Option<&BTreeSet<PathBuf>>,
    threads: usize,
    cancelled: &CancellationToken,
) -> Scan {
    let folders: Option<Vec<_>> =
        folders.map(|folders| folders.iter().filter_map(|path| in_roots(roots, path)).collect());
    // Where to start: the given folders, or every root.
    let start: Vec<_> = match &folders {
        Some(folders) => folders.clone(),
        None => roots.iter().map(|root| root.path.clone()).collect(),
    };
    let mut next: Vec<_> = start
        .into_iter()
        .map(|path| Folder {
            // A root is always searched.
            symlink: roots.iter().any(|root| root.path == path).then_some(false),
            path,
            in_level: false,
        })
        .collect();

    let mut scan = Scan { folders, ..Scan::default() };
    // One depth after the other. Nearly every level is directly in a root.
    while !next.is_empty() {
        let visits: Vec<_> = stream::iter(next)
            .take_until(cancelled.cancelled())
            .map(|folder| visit(roots, folder))
            .buffer_unordered(threads)
            .collect()
            .await;
        // Collect the levels, and the subfolders for the next depth.
        next = Vec::new();
        for (subfolders, Visited { folder, without_info, levels }) in visits {
            next.extend(subfolders);
            match levels {
                Ok(levels) => {
                    scan.levels.extend(levels.into_iter().map(|level| (level.path.clone(), level)));
                    scan.without_info.extend(without_info.then_some(folder));
                }
                Err(error) => scan.unreadable.push((folder, error)),
            }
        }
    }
    scan
}

/// Lists a folder. Returns its subfolders to search, and the levels that it is or has
/// as zips.
async fn visit(roots: &[Root], folder: Folder) -> (Vec<Folder>, Visited) {
    let Folder { path, symlink, in_level } = folder;
    let entries = match list(&path).await {
        Ok(entries) => entries,
        Err(error) => {
            return (Vec::new(), Visited { folder: path, without_info: false, levels: Err(error) });
        }
    };

    // Editors' backups are not levels, but are searched.
    let is_autosaves = path.as_os_str().as_encoded_bytes().ends_with(b"autosaves");
    let info = find_info(&path, &entries).await;
    let in_level = in_level || info.is_some();
    let root = root_of(roots, &path).filter(|_| !is_autosaves);
    // Worth a warning. An empty folder is not.
    let without_info = root.is_some() && info.is_none() && !entries.is_empty();
    let mut levels = Vec::new();
    if let (Some(root), Some(info)) = (root, info) {
        let files = entries.iter().filter(|entry| entry.kind != Kind::Folder);
        levels.push(Found {
            path: path.clone(),
            wip: root.wip,
            info: Some(info.to_owned()),
            files: files.filter_map(|file| Some(file.name.to_str()?.to_owned())).collect(),
        });
    }

    // The subfolders to search, also those of a level, and the zips.
    let mut folders = Vec::new();
    for Entry { name, kind } in entries {
        let is_zip = || Path::new(&name).extension().is_some_and(|e| e.eq_ignore_ascii_case("zip"));
        let path = path.join(&name);
        let is_folder = match kind {
            Kind::File => false,
            Kind::Folder => true,
            Kind::Symlink => fs::metadata(&path).await.is_ok_and(|target| target.is_dir()),
        };
        if is_folder {
            folders.push(Folder { path, symlink: Some(kind == Kind::Symlink), in_level });
        } else if FIND_ZIPS
            && is_zip()
            && !in_level
            && let Some(root) = root_of(roots, &path)
        {
            levels.push(Found { path, wip: root.wip, info: None, files: Vec::new() });
        }
    }
    // The subfolders of a symlink are not searched. Whether this is one is only looked up
    // if it matters.
    if !folders.is_empty() {
        let symlink = match symlink {
            Some(symlink) => symlink,
            None => fs::symlink_metadata(&path).await.is_ok_and(|folder| folder.is_symlink()),
        };
        if symlink {
            folders.clear();
        }
    }
    (folders, Visited { folder: path, without_info, levels: Ok(levels) })
}

/// Everything in a folder, or nothing if there is no such folder.
async fn list(folder: &Path) -> io::Result<Vec<Entry>> {
    let mut listed = match fs::read_dir(folder).await {
        Err(error) if matches!(error.kind(), ErrorKind::NotFound | ErrorKind::NotADirectory) => {
            return Ok(Vec::new());
        }
        listed => listed?,
    };
    let mut entries = Vec::new();
    while let Some(entry) = listed.next_entry().await? {
        // Usually part of the listing, so this does not look up the file.
        let kind = entry.file_type().await?;
        let kind = if kind.is_symlink() {
            Kind::Symlink
        } else if kind.is_dir() {
            Kind::Folder
        } else {
            Kind::File
        };
        entries.push(Entry { name: entry.file_name(), kind });
    }
    Ok(entries)
}

/// The name of the Info.dat. `info.dat` takes priority over `Info.dat`.
async fn find_info(folder: &Path, entries: &[Entry]) -> Option<&'static str> {
    let mut found = None;
    for Entry { name, kind } in entries {
        let name = match name.to_str() {
            Some("info.dat") => "info.dat",
            Some("Info.dat") => "Info.dat",
            _ => continue,
        };
        let is_file = match kind {
            Kind::File => true,
            Kind::Folder => false,
            Kind::Symlink => fs::metadata(folder.join(name)).await.is_ok_and(|file| file.is_file()),
        };
        if is_file && found != Some("info.dat") {
            found = Some(name);
        }
    }
    found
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
