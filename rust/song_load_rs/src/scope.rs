//! Which levels a refresh covers.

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
    /// Covers both. For requests that become a single refresh.
    pub fn and(self, other: Self) -> Self {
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
