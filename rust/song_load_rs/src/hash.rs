//! Level hashing.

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

/// An unreadable file contributes whatever was
/// read before the failure, and hashing carries on.
fn update_file(sha: &mut Sha1, level: &BeatmapSource, name: &Path) {
    let Ok(mut file) = level.open_file(name) else {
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

/// `missing` gets the name of each file that does not exist.
pub fn hash_v2<'a>(
    level: &BeatmapSource,
    beatmaps: impl IntoIterator<Item = &'a Path>,
    mut missing: impl FnMut(&Path),
) -> Option<String> {
    let mut sha = Sha1::new();
    update_file(&mut sha, level, level.get_info_dat_name()?);

    for name in beatmaps {
        if !level.has_file(name) {
            missing(name);
            continue;
        }
        update_file(&mut sha, level, name);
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
    update_file(&mut sha, level, info);
    update_file(&mut sha, level, audio);

    for difficulty in difficulties {
        if !level.has_file(difficulty.beatmap) {
            missing(difficulty.beatmap);
            // Also skips this entry's lightshow.
            continue;
        }
        update_file(&mut sha, level, difficulty.beatmap);

        if difficulty.lightshow.as_os_str().is_empty() {
            continue;
        }
        if !level.has_file(difficulty.lightshow) {
            missing(difficulty.lightshow);
            continue;
        }
        update_file(&mut sha, level, difficulty.lightshow);
    }

    Some(hex(&sha.finalize()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::Folder;

    fn v2(level: &Folder, beatmaps: &[&str]) -> Option<String> {
        hash_v2(
            &BeatmapSource::Directory(level.0.clone()),
            beatmaps.iter().map(Path::new),
            |_| {},
        )
    }

    fn v4(level: &Folder, audio: &str, difficulties: &[(&str, &str)]) -> Option<String> {
        let difficulties = difficulties
            .iter()
            .map(|(beatmap, lightshow)| DifficultyFiles {
                beatmap: Path::new(beatmap),
                lightshow: Path::new(lightshow),
            });
        hash_v4(
            &BeatmapSource::Directory(level.0.clone()),
            Path::new(audio),
            difficulties,
            |_| {},
        )
    }

    /// PC SongCore hashes the files' bytes back to back, in listed order.
    fn sha(content: &str) -> Option<String> {
        Some(hex(&Sha1::digest(content)))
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
