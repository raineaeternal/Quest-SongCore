//! Level hashing.

use std::fs::File;
use std::io::{ErrorKind, Read};
use std::path::Path;

use sha1::{Digest, Sha1};

use crate::level::info_path;

/// One entry of `difficultyBeatmaps` in a V4 Info.dat.
#[derive(Clone, Copy)]
pub struct DifficultyFiles<'a> {
    pub beatmap: &'a Path,
    /// Empty when the difficulty has no lightshow.
    pub lightshow: &'a Path,
}

/// An unreadable file contributes whatever was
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

/// Level IDs embed this string, so it must stay uppercase.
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
            // Also skips this entry's lightshow.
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::Folder;

    fn v2(level: &Folder, beatmaps: &[&str]) -> Option<String> {
        hash_v2(&level.0, beatmaps.iter().map(Path::new), |_| {})
    }

    fn v4(level: &Folder, audio: &str, difficulties: &[(&str, &str)]) -> Option<String> {
        let difficulties = difficulties
            .iter()
            .map(|(beatmap, lightshow)| DifficultyFiles {
                beatmap: Path::new(beatmap),
                lightshow: Path::new(lightshow),
            });
        hash_v4(&level.0, Path::new(audio), difficulties, |_| {})
    }

    /// PC SongCore hashes the files' bytes back to back, in listed order.
    fn sha(content: &str) -> Option<String> {
        Some(finalize(Sha1::new_with_prefix(content)))
    }

    #[test]
    fn hash_is_uppercase_sha1() {
        assert_eq!(
            sha("abc").unwrap(),
            "A9993E364706816ABA3E25717850C26C9CD0D89D"
        );
    }

    #[test]
    fn v2_hashes_info_then_beatmaps() {
        let level = Folder::new("v2", &["Info.dat", "a", "b"]);
        assert_eq!(v2(&level, &["b", "a", "b"]), sha("Info.datbab"));
        assert_eq!(v2(&level, &["a", "missing", "b"]), sha("Info.datab"));
    }

    #[test]
    fn v4_hashes_info_audio_then_difficulties() {
        let level = Folder::new("v4", &["Info.dat", "audio", "a", "b", "light"]);
        assert_eq!(
            v4(&level, "audio", &[("a", "light"), ("b", "")]),
            sha("Info.dataudioalightb")
        );
        // A missing beatmap skips its lightshow too.
        assert_eq!(
            v4(&level, "audio", &[("missing", "light"), ("b", "missing")]),
            sha("Info.dataudiob")
        );
        assert_eq!(v4(&level, "missing", &[("a", "light")]), None);
    }

    #[test]
    fn lowercase_info_wins_and_info_is_required() {
        let level = Folder::new("info", &["info.dat", "Info.dat"]);
        assert_eq!(v2(&level, &[]), sha("info.dat"));
        assert_eq!(v2(&Folder::new("no-info", &["a"]), &["a"]), None);
    }
}
