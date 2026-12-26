use super::file_version;

use crate::cache::Version;

use std::{collections::BTreeMap, io};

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

    /// Looks the file up only once. `None` if it does not exist.
    pub fn stamp(&mut self, name: &str) -> Option<Version> {
        if let Some(&version) = self.stamps.get(name) {
            return Some(version);
        }
        let details = self.opened().and_then(|folder| folder.details(name));
        let version = details.ok().and_then(file_version)?;
        self.stamps.insert(name.to_owned(), version);
        Some(version)
    }
}
