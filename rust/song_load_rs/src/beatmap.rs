//! Where a level's files come from. Only this knows whether they are files at all:
//! loading, comparing and the cache use what a [`BeatmapSource`] tells them.
//!
//! The functions are async, because a source may have to wait.

use std::fs::{self, File};
use std::io::{self, BufReader, Cursor, ErrorKind, Read, Seek};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};

use sha1_neon::Sha1Neon;
use tokio::task::spawn_blocking;
use zip::ZipArchive;

use crate::cache::{Stamp, Version};
use crate::scan::Found;

/// The most memory to reserve for a zipped file before reading it.
const MAX_RESERVED: u64 = 16 * 1024 * 1024;

/// An open file. Finding an Ogg file's length needs to seek.
pub trait BeatmapFile: Read + Seek + Send {}

impl<T: Read + Seek + Send> BeatmapFile for T {}

/// Names are relative to the level, as its Info.dat spells them.
///
/// Make a new one for each refresh, because it takes each stamp only once. Take the
/// stamp of a file before reading it. If the file changes meanwhile, the stamp does
/// not match the next time.
// TODO: Add a variant for levels on a server, such as FTP. `unpack` would download them.
pub enum BeatmapSource {
    /// Has a stamp for each file.
    Folder(Folder),
    /// Has the Info.dat at its top, and one stamp for all of it.
    Zip(Zip),
}

impl BeatmapSource {
    /// Reads nothing yet.
    pub fn new(found: &Found) -> Self {
        let path = found.path.clone();
        match &found.info {
            Some(info) => {
                let info = info.clone();
                BeatmapSource::Folder(Folder { path, info, stamps: Vec::new() })
            }
            None => BeatmapSource::Zip(Zip { path, stamp: None, archive: None }),
        }
    }

    /// Whether the level still has these stamps, from an earlier [`Self::check`].
    pub async fn is_unchanged(&mut self, old: &[Stamp]) -> bool {
        let Some(first) = old.first() else {
            return false;
        };
        match self {
            // The Info.dat comes first. Another one may have appeared.
            BeatmapSource::Folder(folder) => {
                let names: Vec<_> = old.iter().map(|stamp| &*stamp.name).collect();
                *first.name == folder.info && folder.stamps(&names).await == old
            }
            BeatmapSource::Zip(zip) => old.len() == 1 && zip.stamp().await == *first,
        }
    }

    /// The Info.dat's name and contents. Takes its stamp first.
    pub async fn read_info(&mut self) -> io::Result<(String, Vec<u8>)> {
        let name = match self {
            BeatmapSource::Folder(folder) => {
                let name = folder.info.clone();
                folder.stamps(&[&name]).await;
                name
            }
            BeatmapSource::Zip(zip) => {
                zip.stamp().await;
                let archive = zip.archive().await?;
                let has = |name: &&str| archive.lock().index_for_name(name).is_some();
                ["info.dat", "Info.dat"].into_iter().find(has).ok_or(ErrorKind::NotFound)?.to_owned()
            }
        };
        let contents = self.read(&name).await?;
        Ok((name, contents))
    }

    /// The stamps of a level that uses the files in `names`, and the first of those that
    /// is missing.
    pub async fn check<'a>(&mut self, names: &[&'a str]) -> io::Result<(Vec<Stamp>, Option<&'a str>)> {
        match self {
            BeatmapSource::Folder(folder) => {
                let stamps = folder.stamps(names).await;
                let missing = stamps.iter().position(|stamp| stamp.version.is_none());
                Ok((stamps, missing.map(|index| names[index])))
            }
            BeatmapSource::Zip(zip) => {
                let stamp = zip.stamp().await;
                let mut missing = None;
                if !names.is_empty() {
                    let archive = zip.archive().await?;
                    let archive = archive.lock();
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
    pub async fn open(&mut self, name: &str) -> io::Result<Box<dyn BeatmapFile>> {
        match self {
            BeatmapSource::Folder(folder) => {
                let file = tokio::fs::File::open(folder.path.join(name)).await?;
                Ok(Box::new(file.into_std().await))
            }
            BeatmapSource::Zip(zip) => Ok(Box::new(Cursor::new(zip.read(name).await?))),
        }
    }

    pub async fn read(&mut self, name: &str) -> io::Result<Vec<u8>> {
        match self {
            BeatmapSource::Folder(folder) => tokio::fs::read(folder.path.join(name)).await,
            BeatmapSource::Zip(zip) => zip.read(name).await,
        }
    }

    /// A folder with the files, only because the game needs real ones. A zip is unpacked
    /// to one of its own in `parent`, or reuses that of an earlier call if it has not
    /// changed.
    pub async fn unpack(&mut self, parent: &Path) -> io::Result<PathBuf> {
        let zip = match self {
            BeatmapSource::Folder(folder) => return Ok(folder.path.clone()),
            BeatmapSource::Zip(zip) => zip,
        };
        let mut hasher = Sha1Neon::new();
        hasher.update(zip.path.as_os_str().as_bytes());
        hasher.update(&serde_json::to_vec(&zip.stamp().await)?);
        let (archive, parent) = (zip.archive().await?, parent.to_owned());
        spawn_blocking(move || unpack(&archive, &parent, hasher.finalize())).await?
    }
}

pub struct Folder {
    path: PathBuf,
    info: String,
    /// Those taken so far.
    stamps: Vec<Stamp>,
}

impl Folder {
    /// In the order of `names`. Looks up only those that it has not yet.
    async fn stamps(&mut self, names: &[&str]) -> Vec<Stamp> {
        for &name in names {
            if !self.stamps.iter().any(|stamp| stamp.name == name) {
                let version = file_version(&self.path.join(name)).await;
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
    archive: Option<Archive>,
}

impl Zip {
    async fn stamp(&mut self) -> Stamp {
        if let Some(stamp) = &self.stamp {
            return stamp.clone();
        }
        let version = file_version(&self.path).await;
        self.stamp.insert(Stamp { name: String::new(), version }).clone()
    }

    async fn archive(&mut self) -> io::Result<Archive> {
        if let Some(archive) = &self.archive {
            return Ok(archive.clone());
        }
        let file = BufReader::new(tokio::fs::File::open(&self.path).await?.into_std().await);
        let archive = spawn_blocking(move || ZipArchive::new(file)).await??;
        let archive = Archive(Arc::new(Mutex::new(archive)));
        Ok(self.archive.insert(archive).clone())
    }

    async fn read(&mut self, name: &str) -> io::Result<Vec<u8>> {
        let (archive, name) = (self.archive().await?, name.to_owned());
        spawn_blocking(move || {
            let mut archive = archive.lock();
            let mut file = archive.by_name(&name)?;
            // The size is only what the zip claims, so do not trust a huge one.
            let mut contents = Vec::with_capacity(file.size().min(MAX_RESERVED) as usize);
            file.read_to_end(&mut contents)?;
            Ok(contents)
        })
        .await?
    }
}

/// Reading an entry moves the archive's file position.
#[derive(Clone)]
struct Archive(Arc<Mutex<ZipArchive<BufReader<File>>>>);

impl Archive {
    fn lock(&self) -> MutexGuard<'_, ZipArchive<BufReader<File>>> {
        self.0.lock().expect("the zip lock is never poisoned")
    }
}

/// Deletes a level: a file, or a folder and all that is in it. Fine if it does not exist.
// TODO: Delete on the server, or refuse to, once levels can be remote.
pub async fn delete_level(path: &Path) -> io::Result<()> {
    let deleted = match tokio::fs::symlink_metadata(path).await {
        Ok(metadata) if metadata.is_dir() => tokio::fs::remove_dir_all(path).await,
        Ok(_) => tokio::fs::remove_file(path).await,
        Err(error) => Err(error),
    };
    match deleted {
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(()),
        deleted => deleted,
    }
}

/// `None` if there is no such file.
async fn file_version(path: &Path) -> Option<Version> {
    let file = tokio::fs::metadata(path).await.ok().filter(|file| file.is_file())?;
    let seconds = file.mtime().wrapping_mul(1_000_000_000);
    Some(Version::File {
        size: file.size(),
        modified: seconds.wrapping_add(file.mtime_nsec()),
    })
}

fn unpack(archive: &Archive, parent: &Path, name: String) -> io::Result<PathBuf> {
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
    let unpacked = archive.lock().extract(&partial).map_err(io::Error::from);
    if let Err(error) = unpacked.and_then(|()| fs::rename(&partial, &folder)) {
        let _ = fs::remove_dir_all(&partial);
        return Err(error);
    }
    Ok(folder)
}
