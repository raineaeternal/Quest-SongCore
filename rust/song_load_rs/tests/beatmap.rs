//! Reading beatmaps from folders and zips on disk.

use std::fs::{self, File};
use std::io::{ErrorKind, Write};
use std::path::Path;
use std::sync::RwLock;

use smallvec::smallvec;
use song_load_rs::beatmap::BeatmapSource;
use song_load_rs::cache::{MemCache, SongCache};
use song_load_rs::hash::DifficultyFiles;
use song_load_rs::level::LevelFiles;
use tempfile::tempdir;
use zip::write::{SimpleFileOptions, ZipWriter};

/// Writes `level.zip`, with files whose content is their own name.
fn zipped(folder: &Path, files: &[&str]) -> BeatmapSource {
    let path = folder.join("level.zip");
    let options = SimpleFileOptions::default();
    let mut writer = ZipWriter::new(File::create(&path).unwrap());
    writer.add_directory("folder", options).unwrap();
    for file in files {
        writer.start_file(*file, options).unwrap();
        writer.write_all(file.as_bytes()).unwrap();
    }
    writer.finish().unwrap();
    BeatmapSource::from_path(path).unwrap()
}

fn v4_files(source: &BeatmapSource) -> LevelFiles<'_> {
    LevelFiles {
        source,
        song: Path::new("song"),
        cover: Path::new("cover"),
        audio_data: Some(Path::new("audio")),
        difficulties: smallvec![DifficultyFiles {
            beatmap: Path::new("a"),
            lightshow: Path::new("light"),
        }],
    }
}

#[test]
fn zip_hashes_like_its_folder() {
    let temp = tempdir().unwrap();
    let names = ["Info.dat", "song", "cover", "audio", "a", "light"];
    let zip = zipped(temp.path(), &names);
    let folder = BeatmapSource::Directory(zip.unpack(&temp.path().join("unpacked")).unwrap());

    assert_eq!(v4_files(&zip).missing_file(), None);
    let cache = RwLock::new(MemCache::default());
    let hash = v4_files(&zip).hash(&cache, |_| {});
    assert!(hash.is_some());
    assert_eq!(hash, v4_files(&folder).hash(&cache, |_| {}));

    // It is cached under the zip's own path.
    let cached = cache.read().unwrap().get_cached_song(zip.get_real_path());
    assert_eq!(cached.unwrap().hash, hash);
}

#[test]
fn finds_and_reads_files_in_a_zip() {
    let temp = tempdir().unwrap();
    let zip = zipped(temp.path(), &["Info.dat", "info.dat"]);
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
        v4_files(&zip).missing_file(),
        Some(temp.path().join("level.zip/song"))
    );
}

#[test]
fn unpacks_for_the_game() {
    let temp = tempdir().unwrap();
    let zip = zipped(temp.path(), &["Info.dat", "sub/b"]);
    let parent = temp.path().join("unpacked");
    let directory = zip.unpack(&parent).unwrap();
    assert_eq!(
        fs::read_to_string(directory.join("sub/b")).unwrap(),
        "sub/b"
    );

    // An unchanged zip reuses the directory, and a changed one does not.
    fs::write(directory.join("marker"), "").unwrap();
    let zip = BeatmapSource::from_path(temp.path().join("level.zip")).unwrap();
    assert_eq!(zip.unpack(&parent).unwrap(), directory);
    assert!(directory.join("marker").exists());
    let changed = zipped(temp.path(), &["Info.dat"]).unpack(&parent).unwrap();
    assert_ne!(changed, directory);
}

#[test]
fn never_unpacks_outside_the_folder() {
    let temp = tempdir().unwrap();
    let parent = temp.path().join("unpacked");
    let zip = zipped(temp.path(), &["Info.dat", "../../evil"]);
    assert!(zip.unpack(&parent).is_err());
    assert!(!temp.path().join("evil").exists());
    assert_eq!(fs::read_dir(&parent).unwrap().count(), 0);
}

#[test]
fn directory_needs_no_unpacking() {
    let temp = tempdir().unwrap();
    let source = BeatmapSource::from_path(temp.path()).unwrap();
    let directory = source.unpack(Path::new("/nonexistent")).unwrap();
    assert_eq!(directory, temp.path());
}

#[test]
fn directory_without_files_has_no_fingerprint() {
    let temp = tempdir().unwrap();
    fs::create_dir(temp.path().join("folder")).unwrap();
    for path in [temp.path(), Path::new("/nonexistent")] {
        let source = BeatmapSource::Directory(path.to_owned());
        assert_eq!(source.get_fingerprint(), None);
    }
}

#[test]
fn listed_directory_answers_like_the_filesystem() {
    let temp = tempdir().unwrap();
    let root = temp.path();
    fs::create_dir(root.join("folder")).unwrap();
    for name in ["Info.dat", "a", "folder/b"] {
        fs::write(root.join(name), name).unwrap();
    }
    std::os::unix::fs::symlink(root.join("a"), root.join("link")).unwrap();

    let live = BeatmapSource::Directory(root.to_owned());
    let listed = BeatmapSource::from_path(root).unwrap();
    assert_eq!(listed.get_fingerprint(), live.get_fingerprint());
    assert_eq!(listed.get_info_dat_name(), Some(Path::new("Info.dat")));
    for name in ["a", "./a", "A", "link", "folder/b", "folder", "a/", "", "missing"] {
        let name = Path::new(name);
        assert_eq!(listed.has_file(name), live.has_file(name), "{name:?}");
    }
    assert_eq!(listed.get_file_text(Path::new("a")).unwrap(), "a");
}

/// What is read after a change must not be cached as if it were current.
#[test]
fn listed_directory_keeps_its_fingerprint() {
    let temp = tempdir().unwrap();
    fs::write(temp.path().join("info.dat"), "old").unwrap();
    let listed = BeatmapSource::from_path(temp.path()).unwrap();
    let before = listed.get_fingerprint();
    fs::write(temp.path().join("info.dat"), "changed").unwrap();
    assert_eq!(listed.get_fingerprint(), before);
    let again = BeatmapSource::from_path(temp.path()).unwrap();
    assert_ne!(again.get_fingerprint(), before);
}

#[test]
fn rejects_files_that_are_not_zips() {
    let temp = tempdir().unwrap();
    let path = temp.path().join("level.zip");
    fs::write(&path, "not a zip").unwrap();
    assert!(BeatmapSource::from_path(path).is_err());
    assert!(BeatmapSource::from_path(temp.path().join("missing")).is_err());
}

#[test]
fn fingerprint_follows_symlinks() {
    let temp = tempdir().unwrap();
    let [real, linked] = ["real", "linked"].map(|name| temp.path().join(name));
    fs::create_dir(&real).unwrap();
    fs::create_dir(&linked).unwrap();
    fs::write(real.join("a"), "content").unwrap();
    std::os::unix::fs::symlink(real.join("a"), linked.join("a")).unwrap();
    let [real, linked] =
        [real, linked].map(|path| BeatmapSource::Directory(path).get_fingerprint());
    assert!(real.is_some());
    assert_eq!(real, linked);
}
