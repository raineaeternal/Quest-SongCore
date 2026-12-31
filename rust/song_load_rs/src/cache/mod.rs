//! The hashes and lengths of levels, kept between launches.
//!
//! Nothing here touches the files of a level. A [`BeatmapSource`] makes the stamps,
//! and the cache only compares them.
//!
//! [`BeatmapSource`]: crate::beatmap::BeatmapSource

mod file;
mod stamp;

use std::collections::HashMap;

use serde::{Deserialize, Serialize};

pub use stamp::{Stamps, Version};

/// What is remembered about a level.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CachedLevel {
    /// Of what the rest came from.
    pub stamps: Stamps,
    pub hash: String,
    /// The song's length in seconds, 0 if its file does not say.
    pub length: f32,
}

/// By a text that names the level, which for now is its path.
#[derive(Clone, Debug, Default)]
pub struct Cache {
    levels: HashMap<String, CachedLevel>,
    /// Whether it differs from its file.
    changed: bool,
}

impl Cache {
    /// `None` if the level is not known, or had other stamps.
    pub fn get(&self, level: &str, stamps: &Stamps) -> Option<&CachedLevel> {
        self.get_unchecked(level).filter(|cached| cached.stamps == *stamps)
    }

    /// Whatever stamps the level has now, so it may be outdated. `None` if it is not known.
    pub fn get_unchecked(&self, level: &str) -> Option<&CachedLevel> {
        self.levels.get(level)
    }

    pub fn insert(&mut self, level: String, cached: CachedLevel) {
        self.levels.insert(level, cached);
        self.changed = true;
    }

    /// Forgets the levels that `keep` does not accept.
    pub fn retain(&mut self, keep: impl Fn(&str) -> bool) {
        let before = self.levels.len();
        self.levels.retain(|level, _| keep(level));
        self.changed |= self.levels.len() != before;
    }
}
