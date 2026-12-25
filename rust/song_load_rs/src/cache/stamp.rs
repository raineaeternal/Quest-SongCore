//! Telling whether a level changed, without reading it.

use serde::{Deserialize, Serialize};

/// What a source said about one of its parts before that was read. The same stamp
/// means the same contents.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Stamp {
    /// The name of a file in the level, or empty for the whole level.
    pub name: String,
    /// `None` if it does not exist.
    pub version: Option<Version>,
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
