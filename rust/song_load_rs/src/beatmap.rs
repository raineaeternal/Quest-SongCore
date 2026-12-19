//! Where a beatmap's files come from.
//!
//! Hashing, lengths and file checks only use [`BeatmapSource`], so a new kind
//! of source is a new variant here and nothing there. File names are relative
//! to the beatmap, as Info.dat spells them.

use std::fs::{self, File};
use std::io::{self, BufReader, Cursor, ErrorKind, Read, Seek};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use sha1::{Digest, Sha1};
use zip::ZipArchive;

use crate::utils::hex;

type Archive = ZipArchive<BufReader<File>>;

/// An open beatmap file. Finding an Ogg file's length needs to seek.
pub trait BeatmapFile: Read + Seek {}
impl<T: Read + Seek> BeatmapFile for T {}

pub enum BeatmapSource {
    Directory(PathBuf),
    /// A zip with Info.dat at its top.
    Zip {
        path: PathBuf,
        fingerprint: i32,
        /// Reading an entry moves the archive's file position.
        archive: Mutex<Archive>,
    },
}

impl BeatmapSource {
    /// Opens a directory, or a file as a zip.
    pub fn from_path(path: impl Into<PathBuf>) -> io::Result<Self> {
        let path = path.into();
        let metadata = fs::metadata(&path)?;
        if metadata.is_dir() {
            return Ok(BeatmapSource::Directory(path));
        }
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
            BeatmapSource::Directory(path) | BeatmapSource::Zip { path, .. } => path,
        }
    }

    /// Changes when the files do: a zip's size XOR its modification time in
    /// seconds, or that of every file in a directory, not recursive. `None` if
    /// there are no files or they cannot be listed.
    pub fn get_fingerprint(&self) -> Option<i32> {
        match self {
            BeatmapSource::Directory(path) => {
                let mut hash = None;
                for entry in fs::read_dir(path).ok()? {
                    let file = fs::metadata(entry.ok()?.path()).ok()?;
                    if !file.is_dir() {
                        let value = file.size() as i32 ^ file.mtime() as i32;
                        hash = Some(hash.unwrap_or(0) ^ value);
                    }
                }
                hash
            }
            BeatmapSource::Zip { fingerprint, .. } => Some(*fingerprint),
        }
    }

    /// Whether `name` is a file. False for an empty name.
    pub fn has_file(&self, name: &Path) -> bool {
        match self {
            BeatmapSource::Directory(directory) => directory.join(name).is_file(),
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
            BeatmapSource::Directory(directory) => Ok(Box::new(File::open(directory.join(name))?)),
            BeatmapSource::Zip { archive, .. } => {
                let name = name.to_str().ok_or(ErrorKind::InvalidFilename)?;
                let mut bytes = Vec::new();
                archive
                    .lock()
                    .expect("the zip lock is never poisoned")
                    .by_name(name)?
                    .read_to_end(&mut bytes)?;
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
        ["info.dat", "Info.dat"]
            .into_iter()
            .map(Path::new)
            .find(|name| self.has_file(name))
    }

    /// A directory with the files, for the game to open. A zip is unpacked to one
    /// of its own in `parent`, or reuses that of an earlier call if it has not
    /// changed.
    pub fn unpack(&self, parent: &Path) -> io::Result<PathBuf> {
        let (path, fingerprint, archive) = match self {
            BeatmapSource::Directory(directory) => return Ok(directory.clone()),
            BeatmapSource::Zip {
                path,
                fingerprint,
                archive,
            } => (path, fingerprint, archive),
        };
        let name = hex(&Sha1::digest(path.as_os_str().as_bytes()));
        let name = format!("{name}-{fingerprint:08x}");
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

#[cfg(test)]
mod tests {
    use std::io::Write;
    use std::sync::RwLock;

    use zip::write::{SimpleFileOptions, ZipWriter};

    use super::*;
    use crate::cache::{MemCache, SongCache};
    use crate::hash::DifficultyFiles;
    use crate::level::LevelFiles;
    use crate::testing::Folder;

    /// Zips files whose content is their own name, like [`Folder`].
    fn zipped(folder: &Folder, files: &[&str]) -> BeatmapSource {
        let path = folder.0.join("level.zip");
        let mut writer = ZipWriter::new(File::create(&path).unwrap());
        writer
            .add_directory("folder", SimpleFileOptions::default())
            .unwrap();
        for file in files {
            writer
                .start_file(*file, SimpleFileOptions::default())
                .unwrap();
            writer.write_all(file.as_bytes()).unwrap();
        }
        writer.finish().unwrap();
        BeatmapSource::from_path(path).unwrap()
    }

    fn files(source: &BeatmapSource) -> LevelFiles<'_> {
        LevelFiles {
            source,
            song: Path::new("song"),
            cover: Path::new("cover"),
            audio_data: Some(Path::new("audio")),
            difficulties: vec![DifficultyFiles {
                beatmap: Path::new("a"),
                lightshow: Path::new("light"),
            }],
        }
    }

    fn cached_hash(cache: &RwLock<MemCache>, source: &BeatmapSource) -> Option<String> {
        let song = cache
            .read()
            .unwrap()
            .get_cached_song(source.get_real_path());
        song?.hash
    }

    #[test]
    fn hashes_like_the_folder() {
        let names = ["Info.dat", "song", "cover", "audio", "a", "light"];
        let folder = Folder::new("zip-folder", &names);
        let archive = Folder::new("zip-archive", &[]);
        let zip = zipped(&archive, &names);

        assert_eq!(files(&zip).missing_file(), None);
        let cache = RwLock::new(MemCache::default());
        let hash = files(&zip).hash(&cache, |_| {});
        assert!(hash.is_some());
        assert_eq!(
            hash,
            files(&BeatmapSource::Directory(folder.0.clone())).hash(&cache, |_| {})
        );
        assert_eq!(cached_hash(&cache, &zip), hash);
    }

    #[test]
    fn finds_and_reads_files() {
        let folder = Folder::new("zip-files", &[]);
        let zip = zipped(&folder, &["Info.dat", "info.dat"]);
        assert_eq!(zip.get_info_dat_name(), Some(Path::new("info.dat")));
        assert_eq!(
            zip.get_file_text(Path::new("Info.dat")).unwrap(),
            "Info.dat"
        );
        for name in ["", "folder", "folder/", "missing"] {
            assert!(!zip.has_file(Path::new(name)), "{name}");
        }
        let error = zip.get_file_text(Path::new("missing")).unwrap_err();
        assert_eq!(error.kind(), ErrorKind::NotFound);
        assert_eq!(
            files(&zip).missing_file(),
            Some(folder.0.join("level.zip/song"))
        );
    }

    #[test]
    fn unpacks_for_the_game() {
        let folder = Folder::new("zip-unpack", &[]);
        let zip = zipped(&folder, &["Info.dat", "sub/b"]);
        let parent = folder.0.join("unpacked");
        let directory = zip.unpack(&parent).unwrap();
        assert_eq!(
            fs::read_to_string(directory.join("sub/b")).unwrap(),
            "sub/b"
        );

        // An unchanged zip reuses the directory, and a changed one does not.
        fs::write(directory.join("marker"), "").unwrap();
        let zip = BeatmapSource::from_path(folder.0.join("level.zip")).unwrap();
        assert_eq!(zip.unpack(&parent).unwrap(), directory);
        assert!(directory.join("marker").exists());
        let changed = zipped(&folder, &["Info.dat"]).unpack(&parent).unwrap();
        assert_ne!(changed, directory);
    }

    #[test]
    fn never_unpacks_outside_the_folder() {
        let folder = Folder::new("zip-slip", &[]);
        let parent = folder.0.join("unpacked");
        let zip = zipped(&folder, &["Info.dat", "../../evil"]);
        assert!(zip.unpack(&parent).is_err());
        assert!(!folder.0.join("evil").exists());
        assert_eq!(fs::read_dir(&parent).unwrap().count(), 0);
    }

    #[test]
    fn directory_needs_no_unpacking() {
        let folder = Folder::new("unpack-directory", &["Info.dat"]);
        let source = BeatmapSource::from_path(&folder.0).unwrap();
        let directory = source.unpack(Path::new("/nonexistent")).unwrap();
        assert_eq!(directory, folder.0);
    }

    #[test]
    fn directory_without_files_has_no_fingerprint() {
        let folder = Folder::new("hash-empty", &[]);
        fs::create_dir(folder.0.join("folder")).unwrap();
        for path in [folder.0.clone(), "/nonexistent".into()] {
            assert_eq!(BeatmapSource::Directory(path).get_fingerprint(), None);
        }
    }

    #[test]
    fn rejects_other_files() {
        let folder = Folder::new("zip-bad", &["level.zip"]);
        assert!(BeatmapSource::from_path(folder.0.join("level.zip")).is_err());
        assert!(BeatmapSource::from_path(folder.0.join("missing")).is_err());
    }
}
