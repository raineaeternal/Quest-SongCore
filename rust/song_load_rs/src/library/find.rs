//! Finding levels on disk.
//!
//! `/sdcard` is a FUSE mount on a headset, where every request costs a round
//! trip. So each folder is listed once, several at a time, and the listing
//! answers what it can.

use std::ffi::OsStr;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use tokio::runtime::Builder;
use tokio::task::JoinSet;

use crate::beatmap::BeatmapSource;

/// Why a path in a level folder was left out.
#[derive(Debug)]
pub enum Skipped {
    NoInfo,
    Unreadable(io::Error),
}

/// Whether zips are levels. Off until zipped levels are tested on a headset;
/// [`BeatmapSource`] can already read them.
const FIND_ZIPS: bool = false;

/// How many folders are listed at the same time.
const MAX_LISTINGS: usize = 8;

/// The level folders anywhere in `root`, as `CollectLevels` found them, and
/// zips if [`FIND_ZIPS`] is set, in no particular order. `skipped` gets every
/// other folder, and what could not be read.
///
/// Symlinked folders can be levels, but are not searched.
pub fn find_levels(
    root: &Path,
    skipped: &mut impl FnMut(&Path, Skipped),
) -> io::Result<Vec<PathBuf>> {
    find(root, FIND_ZIPS, skipped)
}

fn find(
    root: &Path,
    find_zips: bool,
    skipped: &mut impl FnMut(&Path, Skipped),
) -> io::Result<Vec<PathBuf>> {
    let listing = list(root, find_zips)?;
    let runtime = Builder::new_current_thread()
        .max_blocking_threads(MAX_LISTINGS)
        .build()?;
    runtime.block_on(async {
        let mut search = Search {
            find_zips,
            jobs: JoinSet::new(),
            levels: Vec::new(),
        };
        search.enter(root, false, listing, skipped);
        while let Some(visited) = search.jobs.join_next().await {
            if let Some(visited) = visited.expect("listing a folder does not panic") {
                search.add(visited, skipped);
            }
        }
        Ok(search.levels)
    })
}

struct Search {
    find_zips: bool,
    jobs: JoinSet<Option<Visited>>,
    levels: Vec<PathBuf>,
}

impl Search {
    fn add(&mut self, visited: Visited, skipped: &mut impl FnMut(&Path, Skipped)) {
        let Visited {
            path,
            in_level,
            has_info,
            listing,
        } = visited;
        // Editors' backups. Their subfolders are still searched.
        let is_autosaves = path.as_os_str().as_encoded_bytes().ends_with(b"autosaves");
        if !is_autosaves {
            if has_info {
                self.levels.push(path.clone());
            } else {
                skipped(&path, Skipped::NoInfo);
            }
        }
        match listing {
            Ok(listing) => self.enter(&path, in_level || has_info, listing, skipped),
            Err(error) => skipped(&path, Skipped::Unreadable(error)),
        }
    }

    /// `in_level` is whether `folder` is, or is inside, a level. Editors leave
    /// zips there, and those are not separate levels.
    fn enter(
        &mut self,
        folder: &Path,
        in_level: bool,
        listing: Listing,
        skipped: &mut impl FnMut(&Path, Skipped),
    ) {
        for error in listing.errors {
            skipped(folder, Skipped::Unreadable(error));
        }
        if !in_level {
            self.levels.extend(listing.zips);
        }
        let find_zips = self.find_zips;
        for subfolder in listing.folders {
            self.jobs
                .spawn_blocking(move || visit(subfolder, in_level, find_zips));
        }
    }
}

struct Subfolder {
    path: PathBuf,
    is_symlink: bool,
}

struct Visited {
    path: PathBuf,
    /// Whether a folder around this one is a level.
    in_level: bool,
    has_info: bool,
    listing: io::Result<Listing>,
}

/// `None` if the folder is gone, for example because it was just deleted.
fn visit(subfolder: Subfolder, in_level: bool, find_zips: bool) -> Option<Visited> {
    let Subfolder { path, is_symlink } = subfolder;
    let listing = if is_symlink {
        Ok(Listing::default())
    } else {
        list(&path, find_zips)
    };
    if listing.is_err() && !path.is_dir() {
        return None;
    }
    let has_info = listing
        .as_ref()
        .ok()
        .and_then(|listing| listing.has_info)
        .unwrap_or_else(|| {
            BeatmapSource::Directory(path.clone())
                .get_info_dat_name()
                .is_some()
        });
    Some(Visited {
        path,
        in_level,
        has_info,
        listing,
    })
}

/// What one listing of a folder says.
#[derive(Default)]
struct Listing {
    /// `None` if the listing cannot tell, and the file has to be looked up.
    has_info: Option<bool>,
    folders: Vec<Subfolder>,
    zips: Vec<PathBuf>,
    /// For entries that could not be read.
    errors: Vec<io::Error>,
}

fn list(folder: &Path, find_zips: bool) -> io::Result<Listing> {
    let mut listing = Listing::default();
    let mut found_info = false;
    let mut is_unsure = false;
    for entry in fs::read_dir(folder)? {
        let (entry, kind) = match entry.and_then(|entry| Ok((entry.file_type()?, entry))) {
            Ok((kind, entry)) => (entry, kind),
            Err(error) => {
                listing.errors.push(error);
                is_unsure = true;
                continue;
            }
        };
        let name = entry.file_name();
        if kind.is_file() && is_info_dat(&name) {
            found_info = true;
        } else if name.eq_ignore_ascii_case("info.dat") {
            // A symlink, or a spelling that only counts where the filesystem
            // ignores case, as /sdcard does.
            is_unsure = true;
        }

        let is_symlink = kind.is_symlink();
        if kind.is_dir() || is_symlink && entry.path().is_dir() {
            listing.folders.push(Subfolder {
                path: entry.path(),
                is_symlink,
            });
        } else if find_zips && is_zip(&name) && entry.path().is_file() {
            listing.zips.push(entry.path());
        }
    }
    listing.has_info = (found_info || !is_unsure).then_some(found_info);
    Ok(listing)
}

/// The names [`BeatmapSource::get_info_dat_name`] looks for.
fn is_info_dat(name: &OsStr) -> bool {
    name == "info.dat" || name == "Info.dat"
}

fn is_zip(name: &OsStr) -> bool {
    Path::new(name)
        .extension()
        .is_some_and(|extension| extension.eq_ignore_ascii_case("zip"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ignores_folders_deleted_during_the_search() {
        let temp = tempfile::tempdir().unwrap();
        let subfolder = Subfolder {
            path: temp.path().join("deleted"),
            is_symlink: false,
        };
        assert!(visit(subfolder, false, false).is_none());
    }

    /// Tested here because `FIND_ZIPS` is off.
    #[test]
    fn finds_zips_outside_levels() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        for file in [
            // The root is never a level, so its zips count.
            "info.dat",
            "a.zip",
            "pack/b.ZIP",
            "level/info.dat",
            "level/backup.zip",
            "level/nested/backup.zip",
            "level/autosaves/backup.zip",
        ] {
            let file = root.join(file);
            fs::create_dir_all(file.parent().unwrap()).unwrap();
            fs::write(file, "").unwrap();
        }
        fs::create_dir(root.join("folder.zip")).unwrap();

        let mut found = find(root, true, &mut |_, _| {}).unwrap();
        found.sort();
        assert_eq!(
            found,
            ["a.zip", "level", "pack/b.ZIP"].map(|name| root.join(name))
        );
    }
}
