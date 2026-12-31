use super::file_version;

use crate::cache::Version;

use std::collections::BTreeMap;
use std::io::{self, ErrorKind};

use crate::open_folder::OpenFolder;

use std::path::PathBuf;

pub struct BeatmapFolder {
    pub path: PathBuf,
    /// Opened by the first use, if the scan did not.
    pub opened: Option<OpenFolder>,
    pub info: String,
    /// Those taken so far, by file name.
    pub stamps: BTreeMap<String, Version>,
}

impl BeatmapFolder {
    pub fn opened(&mut self) -> io::Result<&OpenFolder> {
        Ok(match &mut self.opened {
            Some(opened) => opened,
            none => none.insert(OpenFolder::open(&self.path)?),
        })
    }

    /// Looks a file that exists up only once. `None` if it does not exist. Another error is not the
    /// same, because without the file, the level would get another hash.
    pub fn stamp(&mut self, name: &str) -> io::Result<Option<Version>> {
        if let Some(&version) = self.stamps.get(name) {
            return Ok(Some(version));
        }
        let details = match self.opened()?.details(name) {
            Ok(details) => details,
            Err(error) => {
                return match error.kind() {
                    // The last two are for names that no file can have.
                    ErrorKind::NotFound
                    | ErrorKind::NotADirectory
                    | ErrorKind::InvalidFilename
                    | ErrorKind::InvalidInput => Ok(None),
                    _ => Err(error),
                };
            }
        };
        let version = file_version(details);
        if let Some(version) = version {
            self.stamps.insert(name.to_owned(), version);
        }
        Ok(version)
    }
}
