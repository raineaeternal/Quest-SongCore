//! Levels on a temporary disk, and a loader for them.
// Not every test file uses all of it.
#![allow(dead_code)]

use std::collections::BTreeMap;
use std::fs::{self, File};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use sha1::{Digest, Sha1};
use song_load_rs::Level;
use song_load_rs::library::Library;
use song_load_rs::queue::Scope;
use song_load_rs::refresh::{LevelLoader, Refreshed};
use song_load_rs::scan::Root;
use tempfile::{TempDir, tempdir};

/// Silence: 8-bit mono at 1000 Hz.
pub fn wav(seconds: f32) -> Vec<u8> {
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

/// PC SongCore hashes the files' bytes back to back.
pub fn sha1(contents: &str) -> String {
    Sha1::digest(contents).iter().map(|byte| format!("{byte:02X}")).collect()
}

pub const INFO: &str = r#"{
    "_version": "2.0.0",
    "_songFilename": "song",
    "_coverImageFilename": "cover",
    "_difficultyBeatmapSets": [{"_difficultyBeatmaps": [{"_beatmapFilename": "map"}]}]
}"#;

/// How many files [`INFO`] names.
pub const NAMED: usize = 3;

pub struct Setup {
    pub temp: TempDir,
    pub loader: LevelLoader,
    pub library: Arc<Library<Level>>,
    /// Used from the next restart.
    pub threads: usize,
}

fn loader(temp: &TempDir, threads: usize) -> LevelLoader {
    LevelLoader::new(temp.path().join("cache.json"), temp.path().join("unpacked"), threads)
}

impl Setup {
    pub fn new() -> Self {
        let temp = tempdir().unwrap();
        for root in ["songs", "wip"] {
            fs::create_dir(temp.path().join(root)).unwrap();
        }
        Setup {
            loader: loader(&temp, 4),
            temp,
            library: Arc::default(),
            threads: 4,
        }
    }

    /// As after the game starts again.
    pub fn restart(&mut self) {
        self.loader = loader(&self.temp, self.threads);
        self.library = Arc::default();
    }

    pub fn path(&self, name: &str) -> PathBuf {
        self.temp.path().join(name)
    }

    pub fn write(&self, name: &str, contents: impl AsRef<[u8]>) {
        let path = self.path(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, contents).unwrap();
    }

    /// A level whose map has its name, so each gets its own ID.
    pub fn add(&self, name: &str) {
        self.write(&format!("{name}/Info.dat"), INFO);
        self.write(&format!("{name}/song"), wav(1.0));
        self.write(&format!("{name}/cover"), "");
        self.write(&format!("{name}/map"), name);
    }

    pub async fn delete(&self, name: &str) {
        song_load_rs::disk::delete(&self.path(name)).await.unwrap();
    }

    /// Changes only the modification time.
    pub fn touch(&self, name: &str) {
        let later = SystemTime::now() + Duration::from_secs(60);
        File::options().write(true).open(self.path(name)).unwrap().set_modified(later).unwrap();
    }

    pub fn roots(&self) -> Vec<Root> {
        [("songs", false), ("wip", true)]
            .map(|(name, wip)| Root { path: self.path(name), wip })
            .to_vec()
    }

    /// Refreshes, and keeps the new library.
    pub async fn refresh(&mut self, scope: Scope) -> Refreshed<Level> {
        let refreshed = self
            .loader
            .refresh(self.library.clone(), &scope, self.roots(), Ok, |_| true)
            .await
            .unwrap();
        self.library = refreshed.library.clone();
        refreshed
    }

    pub fn folders(&self, names: &[&str]) -> Scope {
        Scope::Folders(names.iter().map(|name| self.path(name)).collect())
    }

    /// The names of these levels.
    pub fn names(&self, levels: &[Arc<Level>]) -> Vec<String> {
        levels.iter().map(|level| self.name(&level.path)).collect()
    }

    pub fn name(&self, path: &Path) -> String {
        path.strip_prefix(self.temp.path()).unwrap().display().to_string()
    }

    pub fn level(&self, name: &str) -> Arc<Level> {
        self.library.by_path(&self.path(name)).unwrap().clone()
    }

    /// What is in the library, to compare two.
    pub fn contents(&self) -> BTreeMap<PathBuf, Level> {
        self.library.all().iter().map(|level| (level.path.clone(), (**level).clone())).collect()
    }
}
