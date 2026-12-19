//! Level hashing, `GetCustomLevelHash` in `src/Utils/Hashing.cpp` on `main`.
//!
//! Filenames come from the save data the game has already parsed, so Info.dat
//! is never parsed a second time.

use std::io::ErrorKind;
use std::path::Path;

use sha1::{Digest, Sha1};

use crate::beatmap::BeatmapSource;
use crate::utils::hex;

/// One entry of `difficultyBeatmaps` in a V4 Info.dat.
#[derive(Clone, Copy)]
pub struct DifficultyFiles<'a> {
    pub beatmap: &'a Path,
    /// Empty when the difficulty has no lightshow.
    pub lightshow: &'a Path,
}

const CHUNK_SIZE: usize = 64 * 1024;

/// As `SHA1_NEON::updateFile`: an unreadable file contributes whatever was
/// read before the failure, and hashing carries on. `chunk` is scratch space.
fn update_file(sha: &mut Sha1, chunk: &mut [u8], level: &BeatmapSource, name: &Path) {
    let Ok(mut file) = level.open_file(name) else {
        return;
    };
    loop {
        match file.read(chunk) {
            Ok(0) => break,
            Ok(read) => sha.update(&chunk[..read]),
            Err(error) if error.kind() == ErrorKind::Interrupted => {}
            Err(_) => break,
        }
    }
}

/// `missing` gets the name of each file that does not exist.
pub fn hash_v2<'a>(
    level: &BeatmapSource,
    beatmaps: impl IntoIterator<Item = &'a Path>,
    mut missing: impl FnMut(&Path),
) -> Option<String> {
    let mut sha = Sha1::new();
    let mut chunk = vec![0u8; CHUNK_SIZE];
    update_file(&mut sha, &mut chunk, level, level.get_info_dat_name()?);

    for name in beatmaps {
        if !level.has_file(name) {
            missing(name);
            continue;
        }
        update_file(&mut sha, &mut chunk, level, name);
    }

    Some(hex(&sha.finalize()))
}

/// `missing` gets the name of each file that does not exist.
pub fn hash_v4<'a>(
    level: &BeatmapSource,
    audio: &Path,
    difficulties: impl IntoIterator<Item = DifficultyFiles<'a>>,
    mut missing: impl FnMut(&Path),
) -> Option<String> {
    let info = level.get_info_dat_name()?;
    if !level.has_file(audio) {
        return None;
    }

    let mut sha = Sha1::new();
    let mut chunk = vec![0u8; CHUNK_SIZE];
    update_file(&mut sha, &mut chunk, level, info);
    update_file(&mut sha, &mut chunk, level, audio);

    for difficulty in difficulties {
        if !level.has_file(difficulty.beatmap) {
            missing(difficulty.beatmap);
            // Also skips this entry's lightshow, as the C++ did.
            continue;
        }
        update_file(&mut sha, &mut chunk, level, difficulty.beatmap);

        if difficulty.lightshow.as_os_str().is_empty() {
            continue;
        }
        if !level.has_file(difficulty.lightshow) {
            missing(difficulty.lightshow);
            continue;
        }
        update_file(&mut sha, &mut chunk, level, difficulty.lightshow);
    }

    Some(hex(&sha.finalize()))
}
