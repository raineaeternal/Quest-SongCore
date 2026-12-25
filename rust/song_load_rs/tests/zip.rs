//! Reading levels from zips, which the scan does not find yet.

mod common;

use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::Path;
use std::sync::Arc;

use song_load_rs::Level;
use song_load_rs::beatmap::BeatmapSource;
use song_load_rs::cache::Cache;
use song_load_rs::disk::Disk;
use song_load_rs::scan::Found;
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

fn found(path: &Path, info: Option<&str>) -> Found {
    Found { path: path.to_owned(), wip: false, info: info.map(str::to_owned), files: Vec::new() }
}

fn source(found: &Found) -> BeatmapSource {
    BeatmapSource::new(Arc::default(), found)
}

async fn load(found: &Found, unpack_folder: &Path) -> anyhow::Result<Level> {
    let mut cache = Cache::default();
    let (level, cached) = Level::load(&mut source(found), found, &cache, unpack_folder).await?;
    // The cache entry counts as long as the level does not change.
    cache.insert(found.path.to_str().unwrap().into(), cached.unwrap());
    let again = Level::load(&mut source(found), found, &cache, unpack_folder).await?;
    assert_eq!(again, (level.clone(), None));
    assert!(source(found).is_unchanged(&level.stamps).await);
    Ok(level)
}

#[tokio::test]
async fn loads_like_its_folder() {
    let temp = tempdir().unwrap();
    let path = temp.path().join("level.zip");
    let song = common::wav(2.0);
    let info = common::INFO.as_bytes();
    let files: [(&str, &[u8]); 4] = [("Info.dat", info), ("song", &song), ("cover", b""), ("map", b"map")];
    zipped(&path, &files);
    let zip = load(&found(&path, None), &temp.path().join("unpacked")).await.unwrap();
    assert_eq!(zip.stamps.len(), 1);
    assert_eq!(zip.duration, 2.0);

    let folder = load(&found(&zip.folder, Some("Info.dat")), Path::new("/nonexistent")).await.unwrap();
    assert_eq!((&folder.id, &folder.info), (&zip.id, &zip.info));
    assert_eq!(folder.folder, zip.folder);

    zipped(&path, &files[..3]);
    assert!(!source(&found(&path, None)).is_unchanged(&zip.stamps).await);
    let error = load(&found(&path, None), temp.path()).await.unwrap_err();
    assert_eq!(error.to_string(), "missing level file 'map'");
}

#[tokio::test]
async fn compares_without_opening_the_zip() {
    let temp = tempdir().unwrap();
    let path = temp.path().join("level.zip");
    zipped(&path, &[("Info.dat", b"")]);
    let disk = Arc::new(Disk::default());
    let (stamps, _) = source(&found(&path, None)).check(&[]).await.unwrap();
    let mut source = BeatmapSource::new(disk.clone(), &found(&path, None));
    assert!(source.is_unchanged(&stamps).await);
    // Taken once.
    assert_eq!(source.check(&[]).await.unwrap().0, stamps);
    assert_eq!((disk.requests().lookups, disk.requests().opens), (1, 0));
}

#[tokio::test]
async fn finds_and_reads_files() {
    let temp = tempdir().unwrap();
    let path = temp.path().join("level.zip");
    zipped(&path, &[("Info.dat", b"1"), ("info.dat", b"22")]);
    let mut zip = source(&found(&path, None));
    assert_eq!(zip.read_info().await.unwrap(), ("info.dat".into(), b"22".into()));
    let mut contents = String::new();
    zip.open("Info.dat").await.unwrap().read_to_string(&mut contents).unwrap();
    assert_eq!(contents, "1");
    for name in ["", "folder", "folder/", "missing"] {
        assert_eq!(zip.check(&["Info.dat", name]).await.unwrap().1, Some(name));
    }
    assert!(zip.read("missing").await.is_err());
    fs::write(&path, "not a zip").unwrap();
    assert!(source(&found(&path, None)).read_info().await.is_err());
}

#[tokio::test]
async fn unpacks_for_the_game() {
    let temp = tempdir().unwrap();
    let (path, parent) = (temp.path().join("level.zip"), temp.path().join("unpacked"));
    let found = found(&path, None);
    zipped(&path, &[("Info.dat", b""), ("sub/b", b"b")]);
    let folder = source(&found).unpack(&parent).await.unwrap();
    assert_eq!(fs::read(folder.join("sub/b")).unwrap(), b"b");
    // An unchanged zip reuses the folder, and a changed one does not.
    fs::write(folder.join("marker"), "").unwrap();
    assert_eq!(source(&found).unpack(&parent).await.unwrap(), folder);
    assert!(folder.join("marker").exists());
    zipped(&path, &[("Info.dat", b"")]);
    assert_ne!(source(&found).unpack(&parent).await.unwrap(), folder);
}

#[tokio::test]
async fn never_unpacks_outside_the_folder() {
    let temp = tempdir().unwrap();
    let (path, parent) = (temp.path().join("level.zip"), temp.path().join("unpacked"));
    zipped(&path, &[("Info.dat", b""), ("../../evil", b"")]);
    assert!(source(&found(&path, None)).unpack(&parent).await.is_err());
    assert!(!temp.path().join("evil").exists());
    assert_eq!(fs::read_dir(&parent).unwrap().count(), 0);
}
