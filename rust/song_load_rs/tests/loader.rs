//! Loading, refreshing and deleting levels.

use std::fs;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use song_load_rs::Level;
use song_load_rs::info::InfoVersion;
use song_load_rs::library::Library;
use song_load_rs::loader::{LevelLoader, Progress, Root, delete_files};
use tempfile::{TempDir, tempdir};

/// Silence: 8-bit mono at 1000 Hz.
fn wav(seconds: f32) -> Vec<u8> {
    let size = (seconds * 1000.0) as u32;
    let mut file = Vec::new();
    file.extend(b"RIFF");
    file.extend((36 + size).to_le_bytes());
    file.extend(b"WAVEfmt ");
    file.extend(16_u32.to_le_bytes());
    file.extend([1_u16, 1].map(u16::to_le_bytes).concat());
    file.extend([1000_u32, 1000].map(u32::to_le_bytes).concat());
    file.extend([1_u16, 8].map(u16::to_le_bytes).concat());
    file.extend(b"data");
    file.extend(size.to_le_bytes());
    file.resize(file.len() + size as usize, 128);
    file
}

const INFO: &str = r#"{
    "_version": "2.0.0",
    "_songFilename": "song",
    "_coverImageFilename": "cover",
    "_difficultyBeatmapSets": [{"_difficultyBeatmaps": [{"_beatmapFilename": "map"}]}]
}"#;

struct Setup {
    temp: TempDir,
    loader: LevelLoader,
    levels: Library<Level>,
    progress: Mutex<Vec<Progress>>,
}

impl Setup {
    fn new() -> Self {
        let temp = tempdir().unwrap();
        for root in ["songs", "wip"] {
            fs::create_dir(temp.path().join(root)).unwrap();
        }
        Setup {
            loader: LevelLoader::new(temp.path().join("cache.json")),
            temp,
            levels: Library::default(),
            progress: Mutex::default(),
        }
    }

    fn path(&self, name: &str) -> PathBuf {
        self.temp.path().join(name)
    }

    fn add(&self, name: &str, seconds: f32) {
        let folder = self.path(name);
        fs::create_dir_all(&folder).unwrap();
        fs::write(folder.join("Info.dat"), INFO).unwrap();
        fs::write(folder.join("song"), wav(seconds)).unwrap();
        fs::write(folder.join("cover"), "").unwrap();
        // Hashed, so each level gets its own ID.
        fs::write(folder.join("map"), name).unwrap();
    }

    /// Returns how many levels it loaded, and how many there are.
    async fn refresh(&self, full: bool) -> (usize, usize) {
        self.progress.lock().unwrap().clear();
        let root = |name, wip| Root { path: self.path(name), wip };
        let roots = vec![root("songs", false), root("wip", true)];
        let loaded = self
            .loader
            .load(
                roots,
                self.path("unpacked"),
                |path| !full && self.levels.contains(path),
                |progress| self.progress.lock().unwrap().push(progress),
            )
            .await;
        let levels: Vec<_> = loaded.levels.into_iter().map(Arc::new).collect();
        let count = levels.len();
        if full {
            self.levels.replace(levels);
        } else {
            self.levels.add(levels);
        }
        (count, loaded.total)
    }

    fn level(&self, name: &str) -> Arc<Level> {
        self.levels.by_path(&self.path(name)).unwrap()
    }

    fn progress(&self) -> Vec<Progress> {
        self.progress.lock().unwrap().clone()
    }
}

#[tokio::test]
async fn loads_levels_and_reports_progress() {
    let setup = Setup::new();
    setup.add("songs/a", 12.5);
    setup.add("wip/b", 7.0);
    setup.add("songs/broken", 1.0);
    fs::remove_file(setup.path("songs/broken/cover")).unwrap();

    assert_eq!(setup.refresh(true).await, (2, 3));
    let found = Progress::Found { loaded: 0, total: 3 };
    assert_eq!(setup.progress(), [found, Progress::Tried, Progress::Tried, Progress::Tried]);

    let level = setup.level("songs/a");
    assert_eq!((level.duration, level.wip), (12.5, false));
    assert_eq!(level.info.version, InfoVersion::V2);
    let wip = setup.level("wip/b");
    assert!(wip.id.starts_with("custom_level_") && wip.id.ends_with(" WIP"));
    assert!(setup.levels.by_id(&wip.id).is_some());
    assert!(setup.path("cache.json").is_file());
}

#[tokio::test]
async fn loads_a_v4_level() {
    let setup = Setup::new();
    setup.add("songs/a", 2.0);
    let folder = setup.path("songs/a");
    // With a byte order mark, and entries that the game skips.
    let info = r#"{
        "version": "4.0.1",
        "audio": {"songFilename": "song", "audioDataFilename": "audio"},
        "coverImageFilename": "cover",
        "difficultyBeatmaps": [
            null,
            {"beatmapDataFilename": "map", "lightshowDataFilename": "lights"},
            {"beatmapDataFilename": "map"}
        ]
    }"#;
    let info = format!("\u{feff}{info}");
    fs::write(folder.join("Info.dat"), &info).unwrap();
    fs::write(folder.join("audio"), "").unwrap();
    // The level does not load without every file it names.
    assert_eq!(setup.refresh(true).await, (0, 1));
    fs::write(folder.join("lights"), "").unwrap();
    assert_eq!(setup.refresh(true).await, (1, 1));

    let level = setup.level("songs/a");
    assert_eq!(level.info.version, InfoVersion::V4);
    assert_eq!((&*level.info_text, level.duration), (&*info, 2.0));
    assert_eq!(level.info.difficulties.len(), 2);
}

#[tokio::test]
async fn skips_an_info_dat_without_json_or_difficulties() {
    let setup = Setup::new();
    setup.add("songs/a", 1.0);
    let empty = INFO.replace(r#"{"_beatmapFilename": "map"}"#, "");
    for info in [&INFO[1..], &empty] {
        fs::write(setup.path("songs/a/Info.dat"), info).unwrap();
        assert_eq!(setup.refresh(true).await, (0, 1));
    }
}

#[tokio::test]
async fn loads_only_new_levels_unless_full() {
    let setup = Setup::new();
    setup.add("songs/a", 1.0);
    setup.refresh(true).await;
    let old = setup.level("songs/a");

    setup.add("songs/b", 2.0);
    assert_eq!(setup.refresh(false).await, (1, 2));
    let found = Progress::Found { loaded: 1, total: 2 };
    assert_eq!(setup.progress(), [found, Progress::Tried]);
    let kept = setup.level("songs/a");
    assert!(Arc::ptr_eq(&old, &kept));

    // A full one also drops the levels that are gone.
    fs::remove_dir_all(setup.path("songs/b")).unwrap();
    assert_eq!(setup.refresh(true).await, (1, 1));
    assert_eq!(setup.levels.all().len(), 1);
}

#[tokio::test]
async fn uses_the_saved_cache() {
    let setup = Setup::new();
    setup.add("songs/a", 3.0);
    setup.refresh(true).await;
    let file = setup.path("cache.json");
    let saved = fs::read_to_string(&file).unwrap();
    assert!(saved.contains("3.0"), "{saved}");
    fs::write(&file, saved.replace("3.0", "4.0")).unwrap();

    // As after a restart.
    let setup = Setup {
        loader: LevelLoader::new(&file),
        ..setup
    };
    setup.refresh(true).await;
    assert_eq!(setup.level("songs/a").duration, 4.0);
}

#[tokio::test]
async fn an_unknown_length_is_0_and_not_remembered() {
    let setup = Setup::new();
    setup.add("songs/a", 1.0);
    fs::write(setup.path("songs/a/song"), "not audio").unwrap();
    setup.refresh(true).await;
    assert_eq!(setup.level("songs/a").duration, 0.0);
    let saved = fs::read_to_string(setup.path("cache.json")).unwrap();
    assert!(!saved.contains("songDuration"), "{saved}");
}

#[tokio::test]
async fn deletes_a_level_and_its_files() {
    let setup = Setup::new();
    setup.add("songs/a", 1.0);
    setup.add("songs/b", 2.0);
    setup.refresh(true).await;
    let level = setup.level("songs/a");
    delete_files(&level).await;
    setup.levels.remove(&level.path);
    assert!(!level.path.exists());
    assert!(setup.levels.by_path(&level.path).is_none());
    assert!(setup.levels.by_id(&level.id).is_none());
    assert_eq!(setup.levels.all().len(), 1);
}
