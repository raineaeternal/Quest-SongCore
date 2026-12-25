//! All access to the files of levels, counted.
//!
//! On a headset `/sdcard` is a FUSE mount, so the number of requests decides how
//! long loading takes.

use std::ffi::OsString;
use std::fs::Metadata;
use std::io::{self, ErrorKind};
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};

use tokio::fs::{self, File};

/// How often files were accessed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Requests {
    /// Folders that were listed.
    pub lists: usize,
    /// Files that were looked up.
    pub lookups: usize,
    /// Files that were opened.
    pub opens: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    File,
    Folder,
    /// To either.
    Symlink,
}

#[derive(Debug)]
pub struct Entry {
    pub name: OsString,
    pub kind: Kind,
}

/// Reads files, and counts it.
#[derive(Debug, Default)]
pub struct Disk {
    lists: AtomicUsize,
    lookups: AtomicUsize,
    opens: AtomicUsize,
}

impl Disk {
    /// The requests since it was created.
    pub fn requests(&self) -> Requests {
        Requests {
            lists: self.lists.load(Relaxed),
            lookups: self.lookups.load(Relaxed),
            opens: self.opens.load(Relaxed),
        }
    }

    /// Everything in a folder, or nothing if there is no such folder.
    pub async fn list(&self, folder: &Path) -> io::Result<Vec<Entry>> {
        self.lists.fetch_add(1, Relaxed);
        let mut listed = match fs::read_dir(folder).await {
            Err(error) if matches!(error.kind(), ErrorKind::NotFound | ErrorKind::NotADirectory) => {
                return Ok(Vec::new());
            }
            listed => listed?,
        };
        let mut entries = Vec::new();
        while let Some(entry) = listed.next_entry().await? {
            // Usually part of the listing, so this is not another request.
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

    /// Follows symlinks.
    pub async fn look_up(&self, path: &Path) -> io::Result<Metadata> {
        self.lookups.fetch_add(1, Relaxed);
        fs::metadata(path).await
    }

    pub async fn open(&self, path: &Path) -> io::Result<File> {
        self.opens.fetch_add(1, Relaxed);
        File::open(path).await
    }

    /// The whole file.
    pub async fn read(&self, path: &Path) -> io::Result<Vec<u8>> {
        self.opens.fetch_add(1, Relaxed);
        fs::read(path).await
    }
}

/// Deletes a file, or a folder and all that is in it. Fine if it does not exist.
pub async fn delete(path: &Path) -> io::Result<()> {
    let deleted = match fs::symlink_metadata(path).await {
        Ok(metadata) if metadata.is_dir() => fs::remove_dir_all(path).await,
        Ok(_) => fs::remove_file(path).await,
        Err(error) => Err(error),
    };
    match deleted {
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(()),
        deleted => deleted,
    }
}
