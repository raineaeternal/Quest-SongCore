//! Reading levels from zips, which the scan does not find yet.

mod common;

use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::Path;

use song_load_rs::cache::{Cache, Stamps};
use song_load_rs::{BeatmapSource, FoundLevel, Level};
use tempfile::tempdir;
use zip::write::{SimpleFileOptions, ZipWriter};

fn zipped(path: &Path, files: &[(&str, &[u8])]) {
    let options = SimpleFileOptions::default();
    let mut writer = ZipWriter::new(File::create(path).unwrap());
    writer.add_directory("folder", options).unwrap();
    for (name, contents) in files {
        writer.start_file(*name, options).unwrap();
        writer.write_all(contents).unwrap();
    }
    writer.finish().unwrap();
}

fn found(path: &Path, info: Option<&str>) -> FoundLevel {
    FoundLevel { path: path.to_owned(), wip: false, info: info.map(str::to_owned) }
}

fn source(found: &FoundLevel) -> BeatmapSource {
    BeatmapSource::new(found)
}

fn load(found: &FoundLevel, unpack_folder: &Path) -> anyhow::Result<Level> {
    let mut cache = Cache::default();
    let (level, cached) = Level::load(&mut source(found), found, &cache, unpack_folder, true)?;
    // The cache entry counts as long as the level does not change.
    cache.insert(found.path.to_str().unwrap().into(), cached.unwrap());
    let again = Level::load(&mut source(found), found, &cache, unpack_folder, true)?;
    assert_eq!(again, (level.clone(), None));
    assert!(level.is_unchanged());
    Ok(level)
}

#[test]
fn loads_like_its_folder() {
    let temp = tempdir().unwrap();
    let path = temp.path().join("level.zip");
    let song = common::wav(2.0);
    let info = common::INFO.as_bytes();
    let files: [(&str, &[u8]); 4] = [("Info.dat", info), ("song", &song), ("cover", b""), ("map", b"map")];
    zipped(&path, &files);
    let zip = load(&found(&path, None), &temp.path().join("unpacked")).unwrap();
    assert!(matches!(zip.stamps, Stamps::Zip(_)));
    assert_eq!(zip.duration, 2.0);

    let folder = load(&found(&zip.folder, Some("Info.dat")), Path::new("/nonexistent")).unwrap();
    assert_eq!((&folder.id, &folder.info), (&zip.id, &zip.info));
    assert_eq!(folder.folder, zip.folder);

    zipped(&path, &files[..3]);
    assert!(!zip.is_unchanged());
    let error = load(&found(&path, None), temp.path()).unwrap_err();
    assert_eq!(error.to_string(), "no difficulties");
    zipped(&path, &[files[0], files[2], files[3]]);
    let error = load(&found(&path, None), temp.path()).unwrap_err();
    assert_eq!(error.to_string(), "missing level file 'song'");
}

#[test]
fn compares_without_opening_the_zip() {
    let temp = tempdir().unwrap();
    let path = temp.path().join("level.zip");
    // Opening it would fail.
    fs::write(&path, "not a zip").unwrap();
    let (stamps, _) = source(&found(&path, None)).check(&[]).unwrap();
    let mut source = source(&found(&path, None));
    assert!(source.is_unchanged(&[], &stamps));
    // Taken once.
    fs::write(&path, "another size").unwrap();
    assert_eq!(source.check(&[]).unwrap().0, stamps);
}

#[test]
fn finds_and_reads_files() {
    let temp = tempdir().unwrap();
    let path = temp.path().join("level.zip");
    zipped(&path, &[("Info.dat", b"1"), ("info.dat", b"22")]);
    let mut zip = source(&found(&path, None));
    assert_eq!(zip.read_info().unwrap(), ("info.dat".into(), b"22".into()));
    let mut contents = String::new();
    zip.open("Info.dat").unwrap().read_to_string(&mut contents).unwrap();
    assert_eq!(contents, "1");
    for name in ["", "folder", "folder/", "missing"] {
        assert_eq!(zip.check(&["Info.dat", name]).unwrap().1, [name]);
    }
    assert!(zip.read("missing").is_err());
    fs::write(&path, "not a zip").unwrap();
    assert!(source(&found(&path, None)).read_info().is_err());
}

#[test]
fn unpacks_for_the_game() {
    let temp = tempdir().unwrap();
    let (path, parent) = (temp.path().join("level.zip"), temp.path().join("unpacked"));
    let found = found(&path, None);
    zipped(&path, &[("Info.dat", b""), ("sub/b", b"b")]);
    let folder = source(&found).unpack(&parent).unwrap();
    assert_eq!(fs::read(folder.join("sub/b")).unwrap(), b"b");
    // An unchanged zip reuses the folder, and a changed one does not.
    fs::write(folder.join("marker"), "").unwrap();
    assert_eq!(source(&found).unpack(&parent).unwrap(), folder);
    assert!(folder.join("marker").exists());
    zipped(&path, &[("Info.dat", b"")]);
    assert_ne!(source(&found).unpack(&parent).unwrap(), folder);
}

#[test]
fn never_unpacks_outside_the_folder() {
    let temp = tempdir().unwrap();
    let (path, parent) = (temp.path().join("level.zip"), temp.path().join("unpacked"));
    zipped(&path, &[("Info.dat", b""), ("../../evil", b"")]);
    assert!(source(&found(&path, None)).unpack(&parent).is_err());
    assert!(!temp.path().join("evil").exists());
    assert_eq!(fs::read_dir(&parent).unwrap().count(), 0);
}
