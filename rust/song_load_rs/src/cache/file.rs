//! The file that a [`Cache`] is saved in.

use std::collections::HashMap;
use std::io::{self, ErrorKind};
use std::path::Path;

use log::{error, warn};
use serde::{Deserialize, Serialize};
use tokio::fs::{self, File};
use tokio::io::AsyncWriteExt;

use super::{Cache, CachedLevel};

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
    pub async fn load(file: &Path) -> Self {
        match read(file).await {
            Ok(Contents { format: FORMAT, levels }) => return Cache { levels, changed: false },
            Ok(Contents { format, .. }) => {
                warn!("Ignoring {}, which has format {format}", file.display());
            }
            Err(error) if error.kind() == ErrorKind::NotFound => {}
            Err(error) => error!("Cannot read {}: {error}", file.display()),
        }
        Cache { levels: HashMap::new(), changed: true }
    }

    /// Writes the file if anything changed. Another file replaces it, so that a crash
    /// cannot damage it.
    pub async fn save(&mut self, file: &Path) -> io::Result<()> {
        if !self.changed {
            return Ok(());
        }
        let contents = serde_json::to_vec(&Contents { format: FORMAT, levels: &self.levels })?;
        let temporary = file.with_extension("json.tmp");
        let mut writer = File::create(&temporary).await?;
        writer.write_all(&contents).await?;
        writer.sync_all().await?;
        fs::rename(&temporary, file).await?;
        self.changed = false;
        Ok(())
    }
}

async fn read(file: &Path) -> io::Result<Contents<HashMap<String, CachedLevel>>> {
    Ok(serde_json::from_slice(&fs::read(file).await?)?)
}
