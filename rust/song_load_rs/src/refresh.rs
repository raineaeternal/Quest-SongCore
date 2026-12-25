//! The result of a refresh.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;

use crate::level::Level;
use crate::library::Library;

/// A new library, and how it differs from the one before.
#[derive(Debug)]
pub struct Refreshed<T> {
    pub library: Arc<Library<T>>,
    /// Levels that are new, or were loaded again.
    pub added: Vec<Arc<T>>,
    /// Levels that are gone, or were replaced by one in `added`.
    pub removed: Vec<Arc<T>>,
}

impl<T> Refreshed<T> {
    pub fn is_unchanged(&self) -> bool {
        self.added.is_empty() && self.removed.is_empty()
    }
}

impl<T: AsRef<Level>> Refreshed<T> {
    /// What changed from `known` to `levels`, which are by path. Without changes, the
    /// library stays `known`.
    pub fn compare(known: Arc<Library<T>>, levels: BTreeMap<PathBuf, Arc<T>>) -> Self {
        // Not by path alone: of a level that was loaded again, the old one is removed and
        // the new one added.
        let is_same = |a: Option<&Arc<T>>, b: &Arc<T>| a.is_some_and(|a| Arc::ptr_eq(a, b));
        let added: Vec<_> = levels
            .iter()
            .filter(|(path, level)| !is_same(known.loaded_from(path), level))
            .map(|(_, level)| level.clone())
            .collect();
        let removed: Vec<_> = known
            .all()
            .iter()
            .filter(|level| !is_same(levels.get(&level.as_ref().as_ref().path), level))
            .cloned()
            .collect();
        let library = if added.is_empty() && removed.is_empty() {
            known
        } else {
            Arc::new(Library::new(levels.into_values()))
        };
        Refreshed { library, added, removed }
    }
}
