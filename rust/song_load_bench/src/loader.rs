use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use anyhow::Result;
use song_load_async::{Level, LevelLoader, Library, Root, Scope};
use tokio::runtime::{self, Runtime};

use crate::fixture::Fixture;
pub use crate::sync::{original::Original, raine::Raine};

/// ID and length by path, to check that all versions load the same.
pub type Summary = BTreeMap<PathBuf, (String, f32)>;

/// One start of the game with one of the versions.
pub trait Loader {
    /// A new start: no levels, and the cache is only on disk.
    fn start(fixture: &Fixture, threads: usize) -> Self;
    /// Finds new levels.
    fn refresh_new(&mut self);
    /// Also picks up levels whose files changed.
    fn refresh_changed(&mut self);
    /// The same in one folder. `false` if this version cannot.
    fn refresh_folder(&mut self, folder: &Path) -> bool;
    /// As if `level` was not there at the last refresh.
    fn forget(&mut self, level: &Path);
    fn summary(&self) -> Summary;
}

/// This branch.
pub struct Async {
    runtime: Runtime,
    loader: LevelLoader,
    roots: Vec<Root>,
    library: Arc<Library<Level>>,
}

impl Async {
    fn refresh(&mut self, scope: Scope, roots: Vec<Root>) {
        let refresh = self.loader.refresh(self.library.clone(), &scope, roots, Ok, |_| true);
        self.library = self.runtime.block_on(refresh).expect("nobody cancels").library;
    }
}

impl Loader for Async {
    fn start(fixture: &Fixture, threads: usize) -> Self {
        Async {
            // As `Runtime` in `songcore`.
            runtime: runtime::Builder::new_multi_thread()
                .worker_threads(2)
                .build()
                .expect("the runtime starts"),
            loader: LevelLoader::new(fixture.cache_file(), fixture.path("unpacked"), threads),
            roots: fixture.roots().map(|(path, wip)| Root { path, wip }).into(),
            library: Arc::default(),
        }
    }

    fn refresh_new(&mut self) {
        self.refresh(Scope::New, self.roots.clone());
    }

    fn refresh_changed(&mut self) {
        self.refresh(Scope::Changed, self.roots.clone());
    }

    fn refresh_folder(&mut self, folder: &Path) -> bool {
        self.refresh(Scope::Folders([folder.to_owned()].into()), self.roots.clone());
        true
    }

    fn forget(&mut self, level: &Path) {
        let levels = self.library.all().iter().filter(|known| known.path != level);
        self.library = Arc::new(Library::new(levels.cloned()));
    }

    fn summary(&self) -> Summary {
        let levels = self.library.all().iter();
        levels.map(|level| (level.path.clone(), (level.id.clone(), level.duration))).collect()
    }
}

/// What the game's own parser gave the sync versions: the names of a level's files. This
/// branch's parser stands in for it, so that all versions parse equally fast.
pub(crate) fn parse(info: &str) -> Result<beatmap_models::v2::Info> {
    Ok(beatmap_models::v2::Info::from_json(info)?)
}
