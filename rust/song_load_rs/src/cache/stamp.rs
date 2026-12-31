//! Telling whether a level changed, without reading it.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

/// What a source said about a level before that was read. The same stamps mean the same
/// contents.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Stamps {
    /// Of each file by its name, with the Info.dat. A file that does not exist has none.
    Files(BTreeMap<String, Version>),
    /// Of the zip itself, and not of the files in it.
    Zip(Version),
}

/// How a source tells versions of the same thing apart.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Version {
    File {
        size: u64,
        /// In nanoseconds since 1970.
        modified: i64,
    },
}
