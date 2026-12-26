//! Where a level's files come from. Only this knows whether they are files at all:
//! loading, comparing and the cache use what a [`BeatmapSource`] tells them.
//!
//! All of this blocks, but only for the disk. See "Network: a hybrid" in
//! docs/song-loading-target.md for what comes from a server.

use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::{self, BufReader, Cursor, ErrorKind, Read, Seek};
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};

use rustix::fs::{FileType, Stat};
use sha1_neon::Sha1Neon;
use zip::ZipArchive;

use crate::cache::{Stamps, Version};
use crate::open_folder::OpenFolder;
use crate::scan::FoundLevel;

pub mod folder;
pub mod beat_zip;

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
    Folder(folder::BeatmapFolder),
    /// Has the Info.dat at its top, and one stamp for all of it.
    Zip(beat_zip::BeatmapZip),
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
                BeatmapSource::Folder(folder::BeatmapFolder {
                    path,
                    opened,
                    info,
                    stamps: BTreeMap::new(),
                })
            }
            None => BeatmapSource::Zip(beat_zip::BeatmapZip {
                path,
                stamp: None,
                archive: None,
            }),
        }
    }

    /// Whether the level still has these stamps, from an earlier [`Self::check`]. `names` are the
    /// files it uses, also those that did not exist, because they may have been added.
    pub fn is_unchanged(&mut self, names: &[&str], old: &Stamps) -> bool {
        match (self, old) {
            // Another Info.dat may have appeared, which counts instead.
            (BeatmapSource::Folder(folder), Stamps::Files(old)) => {
                let info = folder.info.clone();
                let mut is_same = |name: &str| {
                    folder.stamp(name).is_ok_and(|stamp| stamp == old.get(name).copied())
                };
                old.contains_key(&info) && is_same(&info) && names.iter().all(|name| is_same(name))
            }
            (BeatmapSource::Zip(zip), Stamps::Zip(old)) => {
                zip.stamp().is_ok_and(|stamp| stamp == *old)
            }
            _ => false,
        }
    }

    /// Takes the stamp of the Info.dat. For before [`Self::read_info`], if the stamps are needed.
    /// If this fails, reading it does too.
    pub fn stamp_info(&mut self) {
        match self {
            BeatmapSource::Folder(folder) => {
                let name = folder.info.clone();
                let _ = folder.stamp(&name);
            }
            BeatmapSource::Zip(zip) => {
                let _ = zip.stamp();
            }
        }
    }

    /// The Info.dat's name and contents.
    pub fn read_info(&mut self) -> io::Result<(String, Vec<u8>)> {
        let name = match self {
            BeatmapSource::Folder(folder) => folder.info.clone(),
            BeatmapSource::Zip(zip) => {
                let archive = zip.archive()?;
                let has = |name: &&str| archive.index_for_name(name).is_some();
                INFO_NAMES
                    .into_iter()
                    .find(has)
                    .ok_or(ErrorKind::NotFound)?
                    .to_owned()
            }
        };
        let contents = self.read(&name)?;
        Ok((name, contents))
    }

    /// The stamps of a level that uses the files in `names`, and which of those are missing.
    pub fn check<'a>(&mut self, names: &[&'a str]) -> io::Result<(Stamps, Vec<&'a str>)> {
        match self {
            BeatmapSource::Folder(folder) => {
                let mut stamps = BTreeMap::new();
                let mut missing = Vec::new();
                for &name in names {
                    match folder.stamp(name)? {
                        Some(version) => {
                            stamps.insert(name.to_owned(), version);
                        }
                        None => missing.push(name),
                    }
                }
                Ok((Stamps::Files(stamps), missing))
            }
            BeatmapSource::Zip(zip) => {
                let stamp = zip.stamp()?;
                let mut missing = Vec::new();
                if !names.is_empty() {
                    let archive = zip.archive()?;
                    for &name in names {
                        let is_file = !name.is_empty() && !name.ends_with('/');
                        if !is_file || archive.index_for_name(name).is_none() {
                            missing.push(name);
                        }
                    }
                }
                Ok((Stamps::Zip(stamp), missing))
            }
        }
    }

    /// Every stamp that was taken, also of a level that did not load. `None` if a zip's was not.
    pub fn into_stamps(self) -> Option<Stamps> {
        match self {
            BeatmapSource::Folder(folder) => Some(Stamps::Files(folder.stamps)),
            BeatmapSource::Zip(zip) => zip.stamp.map(Stamps::Zip),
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
                folder
                    .opened()?
                    .open_file(name)?
                    .read_to_end(&mut contents)?;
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
        hasher.update(&serde_json::to_vec(&zip.stamp()?)?);
        unpack(zip.archive()?, parent, hasher.finalize())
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
    FileType::from_raw_mode(details.st_mode)
        .is_file()
        .then(|| Version::File {
            size: details.st_size as u64,
            modified: seconds.wrapping_add(details.st_mtime_nsec as i64),
        })
}

/// Unpacks into the folder `name` in `parent`, or returns that at once if it exists.
fn unpack(
    archive: &mut ZipArchive<BufReader<File>>,
    parent: &Path,
    name: String,
) -> io::Result<PathBuf> {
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
