//! Level hashing, `GetCustomLevelHash` in `src/Utils/Hashing.cpp` on `main`.
//!
//! Filenames come from the save data the game has already parsed, so Info.dat
//! is never parsed a second time.

use std::path::Path;

use sha1_neon::Sha1Neon;

use crate::beatmap::BeatmapSource;

/// One entry of `difficultyBeatmaps` in a V4 Info.dat.
#[derive(Clone, Copy)]
pub struct DifficultyFiles<'a> {
    pub beatmap: &'a Path,
    /// Empty when the difficulty has no lightshow.
    pub lightshow: &'a Path,
}

/// As `SHA1_NEON::updateFile`: an unreadable file contributes whatever was
/// read before the failure, and hashing carries on.
fn update_file(hasher: &mut Sha1Neon, level: &BeatmapSource, name: &Path) {
    if let Ok(file) = level.open_file(name) {
        hasher.update_reader(file);
    }
}

/// `missing` gets the name of each file that does not exist.
pub fn hash_v2<'a>(
    level: &BeatmapSource,
    beatmaps: impl IntoIterator<Item = &'a Path>,
    mut missing: impl FnMut(&Path),
) -> Option<String> {
    let mut hasher = Sha1Neon::new();
    update_file(&mut hasher, level, level.get_info_dat_name()?);

    for name in beatmaps {
        if !level.has_file(name) {
            missing(name);
            continue;
        }
        update_file(&mut hasher, level, name);
    }

    Some(hasher.finalize())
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

    let mut hasher = Sha1Neon::new();
    update_file(&mut hasher, level, info);
    update_file(&mut hasher, level, audio);

    for difficulty in difficulties {
        if !level.has_file(difficulty.beatmap) {
            missing(difficulty.beatmap);
            // Also skips this entry's lightshow, as the C++ did.
            continue;
        }
        update_file(&mut hasher, level, difficulty.beatmap);

        if difficulty.lightshow.as_os_str().is_empty() {
            continue;
        }
        if !level.has_file(difficulty.lightshow) {
            missing(difficulty.lightshow);
            continue;
        }
        update_file(&mut hasher, level, difficulty.lightshow);
    }

    Some(hasher.finalize())
}
