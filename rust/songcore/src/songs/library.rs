//! Loading one level, and looking up the loaded ones.

use std::path::Path;
use std::sync::Arc;

use anyhow::Result;
use song_load_rs::load;

use super::{Level, Loaded, Located, SongLoader};
use crate::config::CONFIG;

impl SongLoader {
    /// Loads one level, a folder or a zip, and makes its game object. Blocks.
    pub(super) fn load(&self, path: &Path, wip: bool) -> Result<Level> {
        let unpack_folder = CONFIG
            .read()
            .expect("the config lock is never poisoned")
            .unpack_folder();
        let level = load::load(self.library.cache(), &unpack_folder, path, wip)?;
        let object = self.objects.create(&level)?;
        Ok(level.map(|data| {
            Arc::new(Loaded {
                object,
                info: data.info,
                version: data.version,
                details: data.details,
            })
        }))
    }

    /// The loaded levels, with those that are not WIP first.
    pub fn all(&self) -> Vec<Located> {
        self.library.all()
    }

    /// The level loaded from `path`, or whose files are there.
    pub fn by_path(&self, path: &Path) -> Option<Located> {
        self.library.by_path(path)
    }

    /// Ignores case, as does [`Self::by_hash`].
    pub fn by_id(&self, id: &str) -> Option<Located> {
        self.library.by_id(id)
    }

    pub fn by_hash(&self, hash: &str) -> Option<Located> {
        self.library.by_hash(hash)
    }
}
