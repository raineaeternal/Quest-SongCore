//! Port of `GetCustomLevelHash` in `src/Utils/Hashing.cpp` on `main`.
//!
//! Filenames come from the save data C++ has already parsed, so Info.dat is
//! never parsed a second time.

use std::fs::File;
use std::io::{ErrorKind, Read};
use std::path::{Path, PathBuf};

use sha1::{Digest, Sha1};

/// One entry of `difficultyBeatmaps` in a V4 Info.dat.
pub struct DifficultyFiles<'a> {
    pub beatmap: &'a Path,
    /// Empty when the difficulty has no lightshow.
    pub lightshow: &'a Path,
}

/// Matches `SHA1_NEON::updateFile`: an unreadable file contributes whatever was
/// read before the failure, and hashing carries on.
fn update_file(sha: &mut Sha1, path: &Path) {
    let Ok(mut file) = File::open(path) else {
        return;
    };
    let mut chunk = vec![0u8; 64 * 1024];
    loop {
        match file.read(&mut chunk) {
            Ok(0) => break,
            Ok(read) => sha.update(&chunk[..read]),
            Err(error) if error.kind() == ErrorKind::Interrupted => {}
            Err(_) => break,
        }
    }
}

/// `info.dat` takes priority over `Info.dat`.
fn info_path(level: &Path) -> Option<PathBuf> {
    ["info.dat", "Info.dat"]
        .into_iter()
        .map(|name| level.join(name))
        .find(|path| path.is_file())
}

/// Level IDs embed this string, and C++ writes it in uppercase.
fn finalize(sha: Sha1) -> String {
    sha.finalize()
        .iter()
        .map(|byte| format!("{byte:02X}"))
        .collect()
}

pub fn hash_v2<'a>(
    level: &Path,
    beatmaps: impl IntoIterator<Item = &'a Path>,
    mut missing: impl FnMut(&Path),
) -> Option<String> {
    let mut sha = Sha1::new();
    update_file(&mut sha, &info_path(level)?);

    for name in beatmaps {
        let path = level.join(name);
        if !path.is_file() {
            missing(&path);
            continue;
        }
        update_file(&mut sha, &path);
    }

    Some(finalize(sha))
}

pub fn hash_v4<'a>(
    level: &Path,
    audio: &Path,
    difficulties: impl IntoIterator<Item = DifficultyFiles<'a>>,
    mut missing: impl FnMut(&Path),
) -> Option<String> {
    let info = info_path(level)?;
    let audio = level.join(audio);
    if !audio.is_file() {
        return None;
    }

    let mut sha = Sha1::new();
    update_file(&mut sha, &info);
    update_file(&mut sha, &audio);

    for difficulty in difficulties {
        let beatmap = level.join(difficulty.beatmap);
        if !beatmap.is_file() {
            missing(&beatmap);
            // Also skips this entry's lightshow, as C++ does.
            continue;
        }
        update_file(&mut sha, &beatmap);

        if difficulty.lightshow.as_os_str().is_empty() {
            continue;
        }
        let lightshow = level.join(difficulty.lightshow);
        if !lightshow.is_file() {
            missing(&lightshow);
            continue;
        }
        update_file(&mut sha, &lightshow);
    }

    Some(finalize(sha))
}
