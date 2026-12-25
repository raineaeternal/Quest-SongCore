//! Level hashing. The hashes must match PC SongCore, because level IDs have them.

use std::collections::HashMap;
use std::io;

use sha1_neon::Sha1Neon;
use tokio::task::spawn_blocking;

use crate::beatmap::BeatmapSource;

/// The uppercase SHA-1 of `info`, the contents of the Info.dat, and then `files`, one
/// after the other. Reads each file once, also if several difficulties share it.
pub async fn hash(source: &mut BeatmapSource, info: &str, files: &[&str]) -> io::Result<String> {
    let mut hasher = Sha1Neon::new();
    hasher.update(info.as_bytes());
    // Only what comes again, because maps can be large.
    let mut kept: HashMap<&str, Vec<u8>> = HashMap::new();
    for (index, &name) in files.iter().enumerate() {
        let read = match kept.remove(name) {
            Some(read) => read,
            None => source.read(name).await?,
        };
        let contents;
        (hasher, contents) = spawn_blocking(move || {
            hasher.update(&read);
            (hasher, read)
        })
        .await?;
        if files[index + 1..].contains(&name) {
            kept.insert(name, contents);
        }
    }
    Ok(hasher.finalize())
}
