//! Deciding when to refresh the levels, and which.

use std::collections::BTreeSet;
use std::path::PathBuf;

/// Which levels to look for in every level folder.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub enum Search {
    /// Do not search.
    #[default]
    Nothing,
    /// Load those that are not loaded yet.
    New,
    /// Load all of them again.
    All,
}

/// What a refresh covers.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Scope {
    pub search: Search,
    /// Folders to bring up to date whatever `search` is: the levels in them
    /// are loaded again, and those that are gone are forgotten.
    pub paths: BTreeSet<PathBuf>,
}

impl Scope {
    pub fn every_folder(search: Search) -> Self {
        Scope {
            search,
            paths: BTreeSet::new(),
        }
    }

    pub fn only_folders(paths:impl IntoIterator<Item = PathBuf>) -> Self {
        Scope {
            search: Search::Nothing,
            paths: paths.into_iter().collect(),
        }
    }

    fn update_with(&mut self, other: Scope) {
        self.search = self.search.max(other.search);
        self.paths.extend(other.paths);
    }
}

/// A refresh to run.
#[derive(Debug, PartialEq)]
pub struct Refresh<T, D> {
    pub scope: Scope,
    pub target: T,
    /// Who to tell when it is done.
    pub done: Vec<D>,
}

/// Runs one refresh at a time. Those requested meanwhile become a single one
/// after it.
#[derive(Debug)]
pub struct RefreshQueue<T, D> {
    running: bool,
    next: Option<Refresh<T, D>>,
}

impl<T, D> RefreshQueue<T, D> {
    pub const fn new() -> Self {
        RefreshQueue {
            running: false,
            next: None,
        }
    }

    /// Returns the refresh if the caller has to run it now, and then call
    /// [`RefreshQueue::update_to_next`]. A queued one uses the latest `target`.
    pub fn create_refresh(&mut self, scope: Scope, target: T, done: D) -> Option<Refresh<T, D>> {
        let mut refresh = Refresh {
            scope,
            target,
            done: vec![done],
        };
        if !self.running {
            self.running = true;
            return Some(refresh);
        }
        if let Some(mut waiting) = self.next.take() {
            refresh.scope.update_with(waiting.scope);
            waiting.done.append(&mut refresh.done);
            refresh.done = waiting.done;
        }
        self.next = Some(refresh);
        None
    }

    /// Whether a refresh is running.
    pub fn is_running(&self) -> bool {
        self.running
    }

    /// Ends the running refresh. Returns the next one, for the caller to run.
    pub fn update_to_next(&mut self) -> Option<Refresh<T, D>> {
        let next = self.next.take();
        self.running = next.is_some();
        next
    }
}

impl<T, D> Default for RefreshQueue<T, D> {
    fn default() -> Self {
        Self::new()
    }
}
