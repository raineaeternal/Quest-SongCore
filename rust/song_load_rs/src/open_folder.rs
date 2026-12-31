//! Listing a folder, and finding files in it while it is open.
//!
//! With a full path, FUSE may look up every folder of the path again for each file. std can only
//! do this in an unstable `Dir`, so this is the one place that uses `rustix`.

use std::ffi::{OsStr, OsString};
use std::fs::File;
use std::io;
use std::os::unix::ffi::OsStrExt;
use std::path::Path;

use rustix::fs::{AtFlags, CWD, Dir, FileType, Mode, OFlags, Stat, openat, statat};
// A signal can interrupt a request to FUSE. `File::open` tries again too.
use rustix::io::retry_on_intr;

/// Something in a folder.
pub struct Entry {
    pub name: OsString,
    pub is_symlink: bool,
    /// Of a symlink, what it leads to. `Unknown` if that is nothing.
    pub kind: FileType,
}

pub struct OpenFolder(Dir);

impl OpenFolder {
    pub fn open(path: &Path) -> io::Result<Self> {
        let flags = OFlags::RDONLY | OFlags::DIRECTORY | OFlags::CLOEXEC;
        let folder = retry_on_intr(|| openat(CWD, path, flags, Mode::empty()))?;
        Ok(OpenFolder(Dir::new(folder)?))
    }

    /// Everything in it. Only works once.
    pub fn list(&mut self) -> io::Result<Vec<Entry>> {
        let mut entries = Vec::new();
        while let Some(entry) = self.0.read() {
            let entry = entry?;
            let name = OsStr::from_bytes(entry.file_name().to_bytes());
            if name == "." || name == ".." {
                continue;
            }
            // Usually part of the listing, so this does not look up the file.
            let mut kind = entry.file_type();
            if kind == FileType::Unknown {
                let flags = AtFlags::SYMLINK_NOFOLLOW;
                let details = retry_on_intr(|| statat(self.0.fd()?, name, flags))?;
                kind = FileType::from_raw_mode(details.st_mode);
            }
            let is_symlink = kind == FileType::Symlink;
            if is_symlink {
                kind = self
                    .details(name)
                    .map_or(FileType::Unknown, |target| FileType::from_raw_mode(target.st_mode));
            }
            entries.push(Entry { name: name.to_owned(), is_symlink, kind });
        }
        Ok(entries)
    }

    /// Opens a file in it to read.
    pub fn open_file(&self, name: &str) -> io::Result<File> {
        let flags = OFlags::RDONLY | OFlags::CLOEXEC;
        Ok(retry_on_intr(|| openat(self.0.fd()?, name, flags, Mode::empty()))?.into())
    }

    /// The details of a file in it, or of what a symlink leads to.
    pub fn details(&self, name: impl AsRef<Path>) -> io::Result<Stat> {
        let name = name.as_ref();
        Ok(retry_on_intr(|| statat(self.0.fd()?, name, AtFlags::empty()))?)
    }
}
