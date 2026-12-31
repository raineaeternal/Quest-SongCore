use super::MAX_RESERVED;

use std::io::{self, ErrorKind, Read};

use rustix::fs::stat;


use std::fs::File;

use std::io::BufReader;

use zip::ZipArchive;

use crate::beatmap::file_version;
use crate::cache::Version;

use std::path::PathBuf;

pub struct BeatmapZip {
    pub path: PathBuf,
    /// `None` until it is taken.
    pub stamp: Option<Version>,
    /// Opened by the first use.
    pub archive: Option<ZipArchive<BufReader<File>>>,
}

impl BeatmapZip {
    pub fn stamp(&mut self) -> io::Result<Version> {
        if let Some(version) = self.stamp {
            return Ok(version);
        }
        let version = file_version(stat(&self.path)?).ok_or(ErrorKind::NotFound)?;
        Ok(*self.stamp.insert(version))
    }

    pub fn archive(&mut self) -> io::Result<&mut ZipArchive<BufReader<File>>> {
        Ok(match &mut self.archive {
            Some(archive) => archive,
            none => none.insert(ZipArchive::new(BufReader::new(File::open(&self.path)?))?),
        })
    }

    pub fn read(&mut self, name: &str) -> io::Result<Vec<u8>> {
        let mut file = self.archive()?.by_name(name)?;
        // The size is only what the zip claims, so do not trust a huge one.
        let mut contents = Vec::with_capacity(file.size().min(MAX_RESERVED) as usize);
        file.read_to_end(&mut contents)?;
        Ok(contents)
    }
}
