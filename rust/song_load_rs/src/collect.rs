//! Port of `RuntimeSongLoader::CollectLevels` in
//! `src/SongLoader/RuntimeSongLoader.cpp` on `main`.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// Level folders and whether each is WIP, ordered as `std::set` orders
/// `std::filesystem::path`: component by component. A folder found under both
/// a normal and a WIP root keeps the flag of the first root.
pub type Levels = BTreeMap<PathBuf, bool>;

pub enum Warning<'a> {
    /// The root folder does not exist.
    MissingRoot(&'a Path),
    /// The root folder could not be read.
    Unreadable(&'a Path, std::io::Error),
    /// A folder under a root has no Info.dat.
    NoInfo(&'a Path),
}

/// `info.dat` takes priority over `Info.dat`.
pub fn info_path(level: &Path) -> Option<PathBuf> {
    ["info.dat", "Info.dat"]
        .into_iter()
        .map(|name| level.join(name))
        .find(|path| path.is_file())
}

/// Every folder below `root`, depth first. Like `recursive_directory_iterator`,
/// it does not descend into symbolic links, but reports them when they point
/// at a folder.
fn walk(root: &Path, out: &mut Vec<PathBuf>) -> std::io::Result<()> {
    for entry in std::fs::read_dir(root)?.flatten() {
        let path = entry.path();
        if !path.is_dir() {
            continue;
        }
        out.push(path.clone());
        let is_link = entry.file_type().is_ok_and(|kind| kind.is_symlink());
        if !is_link {
            let _ = walk(&path, out);
        }
    }
    Ok(())
}

fn collect_root(root: &Path, wip: bool, out: &mut Levels, warn: &mut impl FnMut(Warning)) {
    let mut folders = Vec::new();
    if let Err(error) = walk(root, &mut folders) {
        warn(Warning::Unreadable(root, error));
        return;
    }
    for folder in folders {
        // Editors keep backups here; skipped without a warning.
        if folder.to_string_lossy().ends_with("autosaves") {
            continue;
        }
        if info_path(&folder).is_none() {
            warn(Warning::NoInfo(&folder));
            continue;
        }
        out.entry(folder).or_insert(wip);
    }
}

/// `CollectLevels` over every root.
pub fn collect(roots: &[PathBuf], wip: bool, out: &mut Levels, mut warn: impl FnMut(Warning)) {
    for root in roots {
        if !root.exists() {
            warn(Warning::MissingRoot(root));
            continue;
        }
        collect_root(root, wip, out, &mut warn);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_nested_levels() {
        let root = std::env::temp_dir().join(format!("songcore-collect-{}", std::process::id()));
        let level = root.join("pack").join("level");
        std::fs::create_dir_all(level.join("autosaves")).unwrap();
        std::fs::write(level.join("Info.dat"), "{}").unwrap();

        let mut levels = Levels::new();
        let mut warnings = 0;
        collect(&[root.clone()], true, &mut levels, |_| warnings += 1);
        assert_eq!(levels.into_iter().collect::<Vec<_>>(), [(level, true)]);
        // `pack` has no Info.dat.
        assert_eq!(warnings, 1);
        std::fs::remove_dir_all(&root).unwrap();
    }
}
