//! Level hashing. The hashes must match PC SongCore, because level IDs have them.

use std::collections::HashMap;
use std::io;

use sha1_neon::Sha1Neon;

use crate::beatmap::BeatmapSource;

/// The uppercase SHA-1 of `info`, the contents of the Info.dat, and then `files`, one
/// after the other. Reads each file once, also if several difficulties share it.
pub fn hash(source: &mut BeatmapSource, info: &str, files: &[&str]) -> io::Result<String> {
    let mut hasher = Sha1Neon::new();
    hasher.update(info.as_bytes());
    let mut shared: HashMap<&str, Vec<u8>> = HashMap::new();
    for &name in files {
        let is_shared = files.iter().filter(|other| **other == name).count() > 1;
        if !is_shared {
            // In parts, because maps can be large.
            hasher.update_reader(source.open(name)?)?;
        } else if let Some(contents) = shared.get(name) {
            hasher.update(contents);
        } else {
            let contents = source.read(name)?;
            hasher.update(&contents);
            shared.insert(name, contents);
        }
    }
    Ok(hasher.finalize())
}
