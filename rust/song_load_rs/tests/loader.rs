//! Refreshing and deleting, with a stand-in for the game.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use anyhow::{Result, bail};
use song_load_rs::details::SaveDataVersion;
use song_load_rs::level::LevelFiles;
use song_load_rs::library::Level;
use song_load_rs::load::{self, CheckedLevel, FileNames, Game, LevelInfo, Loaded};
use song_load_rs::loader::{Progress, SongLoader, Summary};
use tempfile::{TempDir, tempdir};

/// An `Info.dat` here is a list of file names: song, cover and beatmap. Its
/// levels are their durations.
struct FakeGame;

impl Game for FakeGame {
    type SaveData = Vec<String>;
    type Object = f32;

    fn parse(&self, info: &LevelInfo) -> Result<Vec<String>> {
        Ok(serde_json::from_str(&info.text)?)
    }

    fn names(&self, data: &Vec<String>) -> Result<FileNames> {
        let [song, cover, beatmap] = &data[..] else {
            bail!("wrong number of files");
        };
        Ok(FileNames {
            song: song.clone(),
            cover: cover.clone(),
            audio_data: None,
            difficulties: vec![(beatmap.clone(), String::new())],
        })
    }

    fn length_from_map(&self, _: &Vec<String>, files: &LevelFiles) -> Result<f32> {
        let map = load::read_text(files.source, files.difficulties[0].beatmap)?;
        Ok(map.parse()?)
    }

    fn create(&self, _: Vec<String>, level: &CheckedLevel) -> Result<f32> {
        assert!(level.folder.join(&level.names.song).is_file());
        Ok(level.duration)
    }
}

type Songs = SongLoader<Arc<Loaded<f32>>>;

struct Setup {
    temp: TempDir,
    songs: Songs,
    progress: Mutex<Vec<Progress>>,
}

impl Setup {
    fn new() -> Self {
        let temp = tempdir().unwrap();
        for root in ["songs", "wip"] {
            fs::create_dir(temp.path().join(root)).unwrap();
        }
        let songs = SongLoader::new(temp.path().join("cache.json"));
        Setup {
            temp,
            songs,
            progress: Mutex::default(),
        }
    }

    fn path(&self, name: &str) -> PathBuf {
        self.temp.path().join(name)
    }

    /// The audio is not a real file, so the length comes from the map.
    fn add(&self, name: &str, length: &str) {
        let folder = self.path(name);
        fs::create_dir_all(&folder).unwrap();
        fs::write(folder.join("Info.dat"), r#"["song", "cover", "map"]"#).unwrap();
        fs::write(folder.join("map"), length).unwrap();
        for file in ["song", "cover"] {
            fs::write(folder.join(file), "").unwrap();
        }
    }

    async fn refresh(&self, full: bool) -> Summary {
        let cache = self.songs.cache().clone();
        let unpack = self.path("unpacked");
        self.progress.lock().unwrap().clear();
        self.songs
            .refresh(
                vec![(self.path("songs"), false), (self.path("wip"), true)],
                full,
                move |path, wip| {
                    Ok(load::load(&FakeGame, &cache, &unpack, path, wip)?.map(Arc::new))
                },
                |progress| self.progress.lock().unwrap().push(progress),
            )
            .await
    }

    fn progress(&self) -> Vec<Progress> {
        self.progress.lock().unwrap().clone()
    }
}

#[tokio::test]
async fn loads_levels_and_reports_progress() {
    let setup = Setup::new();
    setup.add("songs/a", "12.5");
    setup.add("wip/b", "7");
    setup.add("songs/broken", "1");
    fs::remove_file(setup.path("songs/broken/cover")).unwrap();

    let summary = setup.refresh(true).await;
    assert_eq!(summary, Summary { loaded: 2, total: 3 });
    let found = Progress::Found { loaded: 0, total: 3 };
    assert_eq!(setup.progress(), [found, Progress::Tried, Progress::Tried, Progress::Tried]);

    let (path, level) = setup.songs.by_path(&setup.path("songs/a")).unwrap();
    assert_eq!(path, setup.path("songs/a"));
    assert_eq!((level.object.object, level.wip), (12.5, false));
    assert_eq!(level.object.version, SaveDataVersion::V3);
    let (_, wip) = setup.songs.by_path(&setup.path("wip/b")).unwrap();
    assert!(wip.id.starts_with("custom_level_") && wip.id.ends_with(" WIP"));
    assert!(setup.songs.by_id(&wip.id).is_some());
    assert!(setup.path("cache.json").is_file());
}

#[tokio::test]
async fn loads_only_new_levels_unless_full() {
    let setup = Setup::new();
    setup.add("songs/a", "1");
    setup.refresh(true).await;
    let old = setup.songs.by_path(&setup.path("songs/a")).unwrap().1;

    setup.add("songs/b", "2");
    let summary = setup.refresh(false).await;
    assert_eq!(summary, Summary { loaded: 1, total: 2 });
    let found = Progress::Found { loaded: 1, total: 2 };
    assert_eq!(setup.progress(), [found, Progress::Tried]);
    let kept = setup.songs.by_path(&setup.path("songs/a")).unwrap().1;
    assert!(Arc::ptr_eq(&old.object, &kept.object));

    // A full one also drops the levels that are gone.
    fs::remove_dir_all(setup.path("songs/b")).unwrap();
    let summary = setup.refresh(true).await;
    assert_eq!(summary, Summary { loaded: 1, total: 1 });
    assert_eq!(setup.songs.all().len(), 1);
}

#[tokio::test]
async fn uses_the_saved_cache() {
    let setup = Setup::new();
    setup.add("songs/a", "3");
    setup.refresh(true).await;
    let file = setup.path("cache.json");
    let saved = fs::read_to_string(&file).unwrap();
    assert!(saved.contains("3.0"), "{saved}");
    fs::write(&file, saved.replace("3.0", "4.0")).unwrap();

    // As after a restart.
    let setup = Setup {
        songs: SongLoader::new(&file),
        ..setup
    };
    setup.refresh(true).await;
    assert_eq!(setup.songs.all()[0].1.object.object, 4.0);
}

#[tokio::test]
async fn deletes_a_level_and_its_files() {
    let setup = Setup::new();
    setup.add("songs/a", "1");
    setup.add("songs/b", "2");
    setup.refresh(true).await;
    let (path, level) = setup.songs.by_path(&setup.path("songs/a")).unwrap();
    setup.songs.delete(path.clone(), &level).await;
    assert!(!path.exists());
    assert!(setup.songs.by_path(&path).is_none());
    assert!(setup.songs.by_id(&level.id).is_none());
    assert_eq!(setup.songs.all().len(), 1);
}

#[tokio::test]
async fn limits_how_many_levels_load_at_once() {
    static LOADING: AtomicUsize = AtomicUsize::new(0);
    static MOST: AtomicUsize = AtomicUsize::new(0);
    let setup = Setup::new();
    for index in 0..30 {
        setup.add(&format!("songs/{index}"), "1");
    }
    let load = |path: &Path, wip| {
        MOST.fetch_max(LOADING.fetch_add(1, Ordering::SeqCst) + 1, Ordering::SeqCst);
        thread::sleep(Duration::from_millis(5));
        LOADING.fetch_sub(1, Ordering::SeqCst);
        Ok(Level {
            id: path.display().to_string(),
            folder: path.to_owned(),
            wip,
            object: (),
        })
    };
    let songs = SongLoader::new(setup.path("other.json"));
    let roots = vec![(setup.path("songs"), false)];
    // The runtime has one thread, so this also shows that loading leaves it free.
    let summary = songs.refresh(roots, true, load, |_| {}).await;
    assert_eq!(summary, Summary { loaded: 30, total: 30 });
    assert_eq!(songs.all().len(), 30);
    let most = MOST.load(Ordering::SeqCst);
    assert!((2..=8).contains(&most), "{most}");
}
