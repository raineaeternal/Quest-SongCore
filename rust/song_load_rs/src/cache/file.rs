//! The file that a [`Cache`] is saved in.

use std::collections::HashMap;
use std::fs;
use std::io::{self, ErrorKind};
use std::path::Path;

use log::{error, warn};
use serde::{Deserialize, Serialize};

use super::Cache;

/// Raise it when an old file would be wrong. It is then ignored and replaced.
const FORMAT: u32 = 1;

/// `L` is owned to read, and borrowed to write.
#[derive(Serialize, Deserialize)]
struct Contents<L> {
    format: u32,
    levels: L,
}

impl Cache {
    /// Empty if the file is missing, damaged or in another format.
    pub fn load(file: &Path) -> Self {
        let contents = fs::read(file)
            .and_then(|contents| Ok(serde_json::from_slice::<Contents<_>>(&contents)?));
        match contents {
            Ok(Contents { format: FORMAT, levels }) => return Cache { levels, changed: false },
            Ok(Contents { format, .. }) => {
                warn!("Ignoring {}, which has format {format}", file.display());
            }
            Err(error) if error.kind() == ErrorKind::NotFound => {}
            Err(error) => error!("Cannot read {}: {error}", file.display()),
        }
        Cache { levels: HashMap::new(), changed: true }
    }

    /// Writes the file if anything changed. Another file replaces it, so that a crash of the
    /// game cannot damage it. This does not wait until it is on the disk, which takes longer
    /// than most refreshes: if the headset loses power, the levels are hashed again.
    pub fn save(&mut self, file: &Path) -> io::Result<()> {
        if !self.changed {
            return Ok(());
        }
        let contents = serde_json::to_vec(&Contents { format: FORMAT, levels: &self.levels })?;
        let temporary = file.with_extension("json.tmp");
        fs::write(&temporary, contents)?;
        fs::rename(&temporary, file)?;
        self.changed = false;
        Ok(())
    }
}
