//! Deciding when to refresh the levels, and which.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

/// What a refresh covers. All of them forget the levels that are gone from what they
/// scan, and check whether the files of WIP levels changed. Those of other levels are only
/// checked in the folders that somebody named, because looking them up is slow.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Scope {
    /// Every root.
    New,
    /// Every root, and whether each level in these folders changed.
    NewAnd(BTreeSet<PathBuf>),
    /// Only these folders, and whether each level in them changed.
    Folders(BTreeSet<PathBuf>),
}

impl Scope {
    /// Covers both.
    fn and(self, other: Self) -> Self {
        match (self, other) {
            (Scope::New, Scope::New) => Scope::New,
            (Scope::Folders(mut folders), Scope::Folders(more)) => {
                folders.extend(more);
                Scope::Folders(folders)
            }
            (Scope::NewAnd(mut folders), Scope::NewAnd(more) | Scope::Folders(more))
            | (Scope::Folders(mut folders), Scope::NewAnd(more)) => {
                folders.extend(more);
                Scope::NewAnd(folders)
            }
            (Scope::New, Scope::NewAnd(folders) | Scope::Folders(folders))
            | (Scope::NewAnd(folders) | Scope::Folders(folders), Scope::New) => {
                Scope::NewAnd(folders)
            }
        }
    }

    /// The only folders to scan, or `None` for every root.
    pub fn folders(&self) -> Option<&BTreeSet<PathBuf>> {
        match self {
            Scope::New | Scope::NewAnd(_) => None,
            Scope::Folders(folders) => Some(folders),
        }
    }

    /// Whether to check the files of a level that is not WIP.
    pub(crate) fn checks(&self, level: &Path) -> bool {
        match self {
            Scope::New => false,
            Scope::NewAnd(folders) | Scope::Folders(folders) => {
                level.ancestors().any(|folder| folders.contains(folder))
            }
        }
    }
}

/// What to do after requesting a refresh.
#[derive(Debug, PartialEq)]
pub enum Requested<D> {
    /// Run it now, and then call [`RefreshQueue::finish`].
    Run(Scope),
    /// It runs later.
    Queued,
    /// It never runs, because the queue was cancelled.
    Cancelled(D),
}

/// Runs one refresh at a time. Those requested meanwhile become a single one after it.
/// `D` is who waits for a refresh.
#[derive(Debug)]
pub struct RefreshQueue<D> {
    /// Who waits for the running refresh. `None` if there is none.
    running: Option<Vec<D>>,
    next: Option<(Scope, Vec<D>)>,
    cancelled: bool,
}

impl<D> Default for RefreshQueue<D> {
    fn default() -> Self {
        RefreshQueue { running: None, next: None, cancelled: false }
    }
}

impl<D> RefreshQueue<D> {
    /// Asks for a refresh of `scope`. If one is running, it becomes part of the next, because the
    /// running one may already have passed what changed.
    pub fn request(&mut self, scope: Scope, waiting: D) -> Requested<D> {
        if self.cancelled {
            return Requested::Cancelled(waiting);
        }
        if self.running.is_none() {
            self.running = Some(vec![waiting]);
            return Requested::Run(scope);
        }
        self.next = Some(match self.next.take() {
            Some((other, mut all)) => {
                all.push(waiting);
                (other.and(scope), all)
            }
            None => (scope, vec![waiting]),
        });
        Requested::Queued
    }

    /// Who waits for the running refresh.
    pub fn running(&self) -> Option<&[D]> {
        self.running.as_deref()
    }

    /// Ends the running refresh. Returns who waited for it, and the next one to run.
    pub fn finish(&mut self) -> (Vec<D>, Option<Scope>) {
        let waited = self.running.take().unwrap_or_default();
        let Some((scope, waiting)) = self.next.take() else {
            return (waited, None);
        };
        self.running = Some(waiting);
        (waited, Some(scope))
    }

    /// Ends everything, for good. Returns who still waited.
    pub fn cancel(&mut self) -> Vec<D> {
        self.cancelled = true;
        let mut waiting = self.running.take().unwrap_or_default();
        waiting.extend(self.next.take().into_iter().flat_map(|(_, waiting)| waiting));
        waiting
    }
}
