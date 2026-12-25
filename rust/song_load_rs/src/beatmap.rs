//! Where a level's files come from. Only this knows whether they are files at all:
//! loading, comparing and the cache use what a [`BeatmapSource`] tells them.
//!
//! All of this blocks, but only for the disk. See "Network: a hybrid" in
//! docs/song-loading-target.md for what comes from a server.

use std::fs::{self, File};
use std::io::{self, BufReader, Cursor, ErrorKind, Read, Seek};
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};

use rustix::fs::{FileType, Stat, stat};
use sha1_neon::Sha1Neon;
use zip::ZipArchive;

use crate::cache::{Stamp, Version};
use crate::open_folder::OpenFolder;
use crate::scan::FoundLevel;

/// What an Info.dat can be called. The first takes priority.
pub(crate) const INFO_NAMES: [&str; 2] = ["info.dat", "Info.dat"];
/// The most memory to reserve for a zipped file before reading it.
const MAX_RESERVED: u64 = 16 * 1024 * 1024;

/// An open file. Finding an Ogg file's length needs to seek.
pub trait BeatmapFile: Read + Seek {}

impl<T: Read + Seek> BeatmapFile for T {}

/// Names are relative to the level, as its Info.dat spells them.
///
/// Make a new one for each refresh, because it takes each stamp only once. Take the
/// stamp of a file before reading it. If the file changes meanwhile, the stamp does
/// not match the next time.
// TODO: Add a variant for levels that were downloaded to memory.
pub enum BeatmapSource {
    /// Has a stamp for each file.
    Folder(Folder),
    /// Has the Info.dat at its top, and one stamp for all of it.
    Zip(Zip),
}

impl BeatmapSource {
    /// Reads nothing yet.
    pub fn new(found: &FoundLevel) -> Self {
        Self::with_folder(found, None)
    }

    /// With the folder that was listed to find the level, so that it is not opened again.
    pub(crate) fn with_folder(found: &FoundLevel, opened: Option<OpenFolder>) -> Self {
        let path = found.path.clone();
        match &found.info {
            Some(info) => {
                let info = info.clone();
                BeatmapSource::Folder(Folder { path, opened, info, stamps: Vec::new() })
            }
            None => BeatmapSource::Zip(Zip { path, stamp: None, archive: None }),
        }
    }

    /// Whether the level still has these stamps, from an earlier [`Self::check`].
    pub fn is_unchanged(&mut self, old: &[Stamp]) -> bool {
        let Some(first) = old.first() else {
            return false;
        };
        match self {
            // The Info.dat comes first. Another one may have appeared.
            BeatmapSource::Folder(folder) => {
                let names: Vec<_> = old.iter().map(|stamp| &*stamp.name).collect();
                *first.name == folder.info && folder.stamps(&names) == old
            }
            BeatmapSource::Zip(zip) => old.len() == 1 && zip.stamp() == *first,
        }
    }

    /// The Info.dat's name and contents. Takes its stamp first.
    pub fn read_info(&mut self) -> io::Result<(String, Vec<u8>)> {
        let name = match self {
            BeatmapSource::Folder(folder) => {
                let name = folder.info.clone();
                folder.stamps(&[&name]);
                name
            }
            BeatmapSource::Zip(zip) => {
                zip.stamp();
                let archive = zip.archive()?;
                let has = |name: &&str| archive.index_for_name(name).is_some();
                INFO_NAMES.into_iter().find(has).ok_or(ErrorKind::NotFound)?.to_owned()
            }
        };
        let contents = self.read(&name)?;
        Ok((name, contents))
    }

    /// The stamps of a level that uses the files in `names`, and the first of those that
    /// is missing.
    pub fn check<'a>(&mut self, names: &[&'a str]) -> io::Result<(Vec<Stamp>, Option<&'a str>)> {
        match self {
            BeatmapSource::Folder(folder) => {
                let stamps = folder.stamps(names);
                let missing = stamps.iter().position(|stamp| stamp.version.is_none());
                Ok((stamps, missing.map(|index| names[index])))
            }
            BeatmapSource::Zip(zip) => {
                let stamp = zip.stamp();
                let mut missing = None;
                if !names.is_empty() {
                    let archive = zip.archive()?;
                    missing = names.iter().copied().find(|name| {
                        name.is_empty() || name.ends_with('/') || archive.index_for_name(name).is_none()
                    });
                }
                Ok((vec![stamp], missing))
            }
        }
    }

    /// Every stamp that was taken, also of a level that did not load.
    pub fn into_stamps(self) -> Vec<Stamp> {
        match self {
            BeatmapSource::Folder(folder) => folder.stamps,
            BeatmapSource::Zip(zip) => zip.stamp.into_iter().collect(),
        }
    }

    /// For files that need not be read whole. A zip's is unpacked to memory, because
    /// compressed data cannot be seeked.
    pub fn open(&mut self, name: &str) -> io::Result<Box<dyn BeatmapFile>> {
        match self {
            BeatmapSource::Folder(folder) => Ok(Box::new(folder.opened()?.open_file(name)?)),
            BeatmapSource::Zip(zip) => Ok(Box::new(Cursor::new(zip.read(name)?))),
        }
    }

    /// The whole contents of a file.
    pub fn read(&mut self, name: &str) -> io::Result<Vec<u8>> {
        match self {
            BeatmapSource::Folder(folder) => {
                let mut contents = Vec::new();
                folder.opened()?.open_file(name)?.read_to_end(&mut contents)?;
                Ok(contents)
            }
            BeatmapSource::Zip(zip) => zip.read(name),
        }
    }

    /// A folder with the files, only because the game needs real ones. A zip is unpacked
    /// to one of its own in `parent`, or reuses that of an earlier call if it has not
    /// changed.
    pub fn unpack(&mut self, parent: &Path) -> io::Result<PathBuf> {
        let zip = match self {
            BeatmapSource::Folder(folder) => return Ok(folder.path.clone()),
            BeatmapSource::Zip(zip) => zip,
        };
        let mut hasher = Sha1Neon::new();
        hasher.update(zip.path.as_os_str().as_bytes());
        hasher.update(&serde_json::to_vec(&zip.stamp())?);
        unpack(zip.archive()?, parent, hasher.finalize())
    }
}

pub struct Folder {
    path: PathBuf,
    /// Opened by the first use, if the scan did not.
    opened: Option<OpenFolder>,
    info: String,
    /// Those taken so far.
    stamps: Vec<Stamp>,
}

impl Folder {
    fn opened(&mut self) -> io::Result<&OpenFolder> {
        Ok(match &mut self.opened {
            Some(opened) => opened,
            none => none.insert(OpenFolder::open(&self.path)?),
        })
    }

    /// In the order of `names`. Looks up only those that it has not yet.
    fn stamps(&mut self, names: &[&str]) -> Vec<Stamp> {
        for &name in names {
            if !self.stamps.iter().any(|stamp| stamp.name == name) {
                let details = self.opened().and_then(|folder| folder.details(name));
                let version = details.ok().and_then(file_version);
                self.stamps.push(Stamp { name: name.to_owned(), version });
            }
        }
        let taken = |name: &&str| self.stamps.iter().find(|stamp| stamp.name == **name).cloned();
        names.iter().filter_map(taken).collect()
    }
}

pub struct Zip {
    path: PathBuf,
    stamp: Option<Stamp>,
    /// Opened by the first use.
    archive: Option<ZipArchive<BufReader<File>>>,
}

impl Zip {
    fn stamp(&mut self) -> Stamp {
        if let Some(stamp) = &self.stamp {
            return stamp.clone();
        }
        let version = stat(&self.path).ok().and_then(file_version);
        self.stamp.insert(Stamp { name: String::new(), version }).clone()
    }

    fn archive(&mut self) -> io::Result<&mut ZipArchive<BufReader<File>>> {
        Ok(match &mut self.archive {
            Some(archive) => archive,
            none => none.insert(ZipArchive::new(BufReader::new(File::open(&self.path)?))?),
        })
    }

    fn read(&mut self, name: &str) -> io::Result<Vec<u8>> {
        let mut file = self.archive()?.by_name(name)?;
        // The size is only what the zip claims, so do not trust a huge one.
        let mut contents = Vec::with_capacity(file.size().min(MAX_RESERVED) as usize);
        file.read_to_end(&mut contents)?;
        Ok(contents)
    }
}

/// Deletes a level: a file, or a folder and all that is in it. Fine if it does not exist.
// TODO: Delete on the server, or refuse to, once levels can be remote.
pub fn delete_level(path: &Path) -> io::Result<()> {
    let deleted = match fs::symlink_metadata(path) {
        Ok(metadata) if metadata.is_dir() => fs::remove_dir_all(path),
        Ok(_) => fs::remove_file(path),
        Err(error) => Err(error),
    };
    match deleted {
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(()),
        deleted => deleted,
    }
}

/// `None` if it is not a file.
fn file_version(details: Stat) -> Option<Version> {
    let seconds = details.st_mtime.wrapping_mul(1_000_000_000);
    FileType::from_raw_mode(details.st_mode).is_file().then(|| Version::File {
        size: details.st_size as u64,
        modified: seconds.wrapping_add(details.st_mtime_nsec as i64),
    })
}

/// Unpacks into the folder `name` in `parent`, or returns that at once if it exists.
fn unpack(archive: &mut ZipArchive<BufReader<File>>, parent: &Path, name: String) -> io::Result<PathBuf> {
    let folder = parent.join(&name);
    if folder.is_dir() {
        return Ok(folder);
    }
    // Renamed when complete, so an interrupted copy is never reused.
    let partial = parent.join(name + ".partial");
    if partial.exists() {
        fs::remove_dir_all(&partial)?;
    }
    fs::create_dir_all(&partial)?;
    // TODO: Test on a headset with a zip made on Linux or macOS. This also applies the
    // zip's Unix permissions and fails if it cannot, which a `parent` on `/sdcard` may
    // not allow.
    let unpacked = archive.extract(&partial).map_err(io::Error::from);
    if let Err(error) = unpacked.and_then(|()| fs::rename(&partial, &folder)) {
        let _ = fs::remove_dir_all(&partial);
        return Err(error);
    }
    Ok(folder)
}
