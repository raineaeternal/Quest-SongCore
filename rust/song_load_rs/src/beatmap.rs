//! Where a beatmap's files come from.
//!
//! Hashing, lengths and file checks only use [`BeatmapSource`], so a new kind
//! of source is a new variant here and nothing there. File names are relative
//! to the beatmap, as Info.dat spells them.

use std::collections::HashSet;
use std::ffi::OsString;
use std::fs::{self, File};
use std::io::{self, BufReader, Cursor, ErrorKind, Read, Seek};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use sha1_neon::Sha1Neon;
use zip::ZipArchive;

/// The most memory to reserve for a zipped file before reading it.
const MAX_RESERVED: u64 = 16 * 1024 * 1024;

type Archive = ZipArchive<BufReader<File>>;

/// An open beatmap file. Finding an Ogg file's length needs to seek.
pub trait BeatmapFile: Read + Seek {}
impl<T: Read + Seek> BeatmapFile for T {}

pub enum BeatmapSource {
    /// Every question goes to the filesystem.
    Directory(PathBuf),
    /// A directory listed once, for asking several questions. Files changed
    /// since then keep the old fingerprint, so nothing stale is cached as new.
    Listed { path: PathBuf, listing: Listing },
    /// A zip with Info.dat at its top.
    Zip {
        path: PathBuf,
        fingerprint: i32,
        /// Reading an entry moves the archive's file position.
        archive: Mutex<Archive>,
    },
}

/// What a directory held when it was listed. Not recursive.
#[derive(Default)]
pub struct Listing {
    files: HashSet<OsString>,
    fingerprint: Option<i32>,
}

impl Listing {
    fn of(directory: &Path) -> io::Result<Self> {
        let mut listing = Listing::default();
        for entry in fs::read_dir(directory)? {
            let entry = entry?;
            // Cheaper than looking up the whole path, but does not follow
            // symlinks.
            let mut file = entry.metadata()?;
            if file.is_symlink() {
                file = fs::metadata(entry.path())?;
            }
            if !file.is_dir() {
                let value = file.size() as i32 ^ file.mtime() as i32;
                listing.fingerprint = Some(listing.fingerprint.unwrap_or(0) ^ value);
            }
            if file.is_file() {
                listing.files.insert(entry.file_name());
            }
        }
        Ok(listing)
    }
}

impl BeatmapSource {
    /// Lists a directory, or opens a file as a zip.
    pub fn from_path(path: impl Into<PathBuf>) -> io::Result<Self> {
        let path = path.into();
        match Listing::of(&path) {
            Ok(listing) => return Ok(BeatmapSource::Listed { path, listing }),
            Err(error) if error.kind() == ErrorKind::NotADirectory => {}
            Err(error) => return Err(error),
        }
        let metadata = fs::metadata(&path)?;
        let archive = ZipArchive::new(BufReader::new(File::open(&path)?))?;
        Ok(BeatmapSource::Zip {
            path,
            fingerprint: metadata.size() as i32 ^ metadata.mtime() as i32,
            archive: Mutex::new(archive),
        })
    }

    /// The directory or zip. This is the beatmap's key in the cache.
    pub fn get_real_path(&self) -> &Path {
        match self {
            BeatmapSource::Directory(path)
            | BeatmapSource::Listed { path, .. }
            | BeatmapSource::Zip { path, .. } => path,
        }
    }

    /// Changes when the files do: a zip's size XOR its modification time in
    /// seconds, or that of every file in a directory, not recursive. `None` if
    /// there are no files or they cannot be listed.
    pub fn get_fingerprint(&self) -> Option<i32> {
        match self {
            BeatmapSource::Directory(path) => Listing::of(path).ok()?.fingerprint,
            BeatmapSource::Listed { listing, .. } => listing.fingerprint,
            BeatmapSource::Zip { fingerprint, .. } => Some(*fingerprint),
        }
    }

    /// Whether `name` is a file. False for an empty name.
    pub fn has_file(&self, name: &Path) -> bool {
        match self {
            BeatmapSource::Directory(directory) => directory.join(name).is_file(),
            // Not listed may still be there: in a subfolder, or spelled
            // differently where case is ignored, as on /sdcard.
            BeatmapSource::Listed { path, listing } => {
                listing.files.contains(name.as_os_str()) || path.join(name).is_file()
            }
            BeatmapSource::Zip { archive, .. } => name.to_str().is_some_and(|name| {
                !name.ends_with('/')
                    && archive
                        .lock()
                        .expect("the zip lock is never poisoned")
                        .index_for_name(name)
                        .is_some()
            }),
        }
    }

    /// Opens a file. A zip's is unpacked to memory, because compressed data
    /// cannot be seeked.
    pub fn open_file(&self, name: &Path) -> io::Result<Box<dyn BeatmapFile>> {
        match self {
            BeatmapSource::Directory(path) | BeatmapSource::Listed { path, .. } => {
                Ok(Box::new(File::open(path.join(name))?))
            }
            BeatmapSource::Zip { archive, .. } => {
                let name = name.to_str().ok_or(ErrorKind::InvalidFilename)?;
                let mut archive = archive.lock().expect("the zip lock is never poisoned");
                let mut file = archive.by_name(name)?;
                // The size is only what the zip claims, so do not trust a huge one.
                let mut bytes = Vec::with_capacity(file.size().min(MAX_RESERVED) as usize);
                file.read_to_end(&mut bytes)?;
                Ok(Box::new(Cursor::new(bytes)))
            }
        }
    }

    /// A whole text file. Fails if it is not UTF-8.
    pub fn get_file_text(&self, name: &Path) -> io::Result<String> {
        io::read_to_string(self.open_file(name)?)
    }

    /// `info.dat` takes priority over `Info.dat`.
    pub fn get_info_dat_name(&self) -> Option<&'static Path> {
        let names = ["info.dat", "Info.dat"].map(Path::new);
        if let BeatmapSource::Listed { listing, .. } = self {
            // Where case is ignored, a listed `Info.dat` is also the `info.dat`
            // that looking it up would find.
            let listed = |name: &&Path| listing.files.contains(name.as_os_str());
            if let Some(name) = names.into_iter().find(listed) {
                return Some(name);
            }
        }
        names.into_iter().find(|name| self.has_file(name))
    }

    /// A directory with the files, for the game to open. A zip is unpacked to one
    /// of its own in `parent`, or reuses that of an earlier call if it has not
    /// changed.
    pub fn unpack(&self, parent: &Path) -> io::Result<PathBuf> {
        let (path, fingerprint, archive) = match self {
            BeatmapSource::Directory(path) | BeatmapSource::Listed { path, .. } => {
                return Ok(path.clone());
            }
            BeatmapSource::Zip {
                path,
                fingerprint,
                archive,
            } => (path, fingerprint, archive),
        };
        let mut path_hasher = Sha1Neon::new();
        path_hasher.update(path.as_os_str().as_bytes());
        let name = format!("{}-{fingerprint:08x}", path_hasher.finalize());
        let directory = parent.join(&name);
        if !directory.is_dir() {
            // Renamed when complete, so an interrupted copy is never reused.
            let partial = parent.join(name + ".partial");
            if partial.exists() {
                fs::remove_dir_all(&partial)?;
            }
            fs::create_dir_all(&partial)?;
            // TODO: Test on a headset with a zip made on Linux or macOS. This also
            // applies the zip's Unix permissions and fails if it cannot, which a
            // `parent` on `/sdcard` may not allow.
            let unpacked = archive
                .lock()
                .expect("the zip lock is never poisoned")
                .extract(&partial)
                .map_err(io::Error::from)
                .and_then(|()| fs::rename(&partial, &directory));
            if let Err(error) = unpacked {
                let _ = fs::remove_dir_all(&partial);
                return Err(error);
            }
        }
        Ok(directory)
    }
}
