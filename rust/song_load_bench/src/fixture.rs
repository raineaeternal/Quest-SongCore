//! Generated levels, the same for every version.

use std::fs::{self, File};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::time::{Duration, SystemTime};

use tempfile::{TempDir, tempdir};

const MAPS: [&str; 5] = ["Easy", "Normal", "Hard", "Expert", "ExpertPlus"];
/// Bytes of each map, from easy to hard: 1.5 MB for a level.
const MAP_SIZES: [usize; 5] = [100_000, 200_000, 300_000, 400_000, 500_000];
const COVER_SIZE: usize = 100_000;
/// Loading only reads both ends of it, so it is sparse.
const SONG_SIZE: u64 = 4_000_000;
pub const SONG_SECONDS: f32 = 180.0;

/// Levels in `songs`, and none in `wip`.
pub struct Fixture {
    temp: TempDir,
    edits: AtomicU64,
}

impl Fixture {
    pub fn new(levels: usize) -> io::Result<Self> {
        let fixture = Fixture { temp: tempdir()?, edits: AtomicU64::new(0) };
        fs::create_dir(fixture.path("wip"))?;
        for index in 0..levels {
            fixture.add(&fixture.level(index), index)?;
        }
        Ok(fixture)
    }

    pub fn path(&self, name: &str) -> PathBuf {
        self.temp.path().join(name)
    }

    pub fn cache_file(&self) -> PathBuf {
        self.path("cache.json")
    }

    /// The folders of levels, and whether they are WIP.
    pub fn roots(&self) -> [(PathBuf, bool); 2] {
        [(self.path("songs"), false), (self.path("wip"), true)]
    }

    pub fn level(&self, index: usize) -> PathBuf {
        self.path("songs").join(format!("{index:05} (Some Song - Some Mapper)"))
    }

    fn add(&self, folder: &Path, index: usize) -> io::Result<()> {
        fs::create_dir_all(folder)?;
        fs::write(folder.join("Info.dat"), info(index))?;
        fs::write(folder.join("cover.jpg"), vec![0; COVER_SIZE])?;
        for (map, size) in MAPS.iter().zip(MAP_SIZES) {
            fs::write(folder.join(format!("{map}Standard.dat")), notes(index, size))?;
        }
        song(&folder.join("song.egg"))
    }

    /// Changes the level's modification time, so that it has to be loaded again.
    pub fn touch(&self, index: usize) -> io::Result<()> {
        // Whole seconds, which is all that the sync versions look at.
        let edit = self.edits.fetch_add(1, Relaxed);
        let time = SystemTime::UNIX_EPOCH + Duration::from_secs(1_800_000_000 + edit);
        let map = self.level(index).join("ExpertPlusStandard.dat");
        File::options().write(true).open(map)?.set_modified(time)
    }
}

fn info(index: usize) -> String {
    let maps: Vec<_> = MAPS.iter().zip([1, 3, 5, 7, 9]).map(|(map, rank)| format!(
        r#"{{"_difficulty":"{map}","_difficultyRank":{rank},"_beatmapFilename":"{map}Standard.dat","_noteJumpMovementSpeed":16,"_noteJumpStartBeatOffset":0.5,"_beatmapColorSchemeIdx":0,"_environmentNameIdx":0,"_customData":{{"_difficultyLabel":"{map} label","_editorOffset":0,"_warnings":[],"_information":[],"_suggestions":["Chroma"],"_requirements":[],"_colorLeft":{{"r":0.9,"g":0.1,"b":0.1}},"_colorRight":{{"r":0.1,"g":0.4,"b":0.9}}}}}}"#
    )).collect();
    format!(
        r#"{{"_version":"2.1.0","_songName":"Song {index}","_songSubName":"","_songAuthorName":"Artist","_levelAuthorName":"Mapper","_beatsPerMinute":174,"_shuffle":0,"_shufflePeriod":0.5,"_previewStartTime":30,"_previewDuration":10,"_songFilename":"song.egg","_coverImageFilename":"cover.jpg","_environmentName":"DefaultEnvironment","_allDirectionsEnvironmentName":"GlassDesertEnvironment","_songTimeOffset":0,"_environmentNames":["DefaultEnvironment"],"_colorSchemes":[],"_customData":{{"_contributors":[{{"_role":"Mapper","_name":"Mapper","_iconPath":""}}]}},"_difficultyBeatmapSets":[{{"_beatmapCharacteristicName":"Standard","_difficultyBeatmaps":[{}]}}]}}"#,
        maps.join(",")
    )
}

/// Loading hashes a map but does not parse it.
fn notes(index: usize, size: usize) -> Vec<u8> {
    let note = format!(r#"{{"b":{index}.5,"x":1,"y":0,"a":0,"c":1,"d":1}},"#);
    note.bytes().cycle().take(size).collect()
}

/// An Ogg Vorbis file with only its first and last page.
fn song(path: &Path) -> io::Result<()> {
    use std::os::unix::fs::FileExt;
    const RATE: u32 = 44_100;
    let page = |flags: u8, samples: i64, body: &[u8]| {
        let mut page = b"OggS\0".to_vec();
        page.push(flags);
        page.extend(samples.to_le_bytes());
        // Serial, sequence number and checksum.
        page.extend([0; 12]);
        page.extend([1, body.len() as u8]);
        page.extend(body);
        page
    };
    let mut header = b"\x01vorbis\0\0\0\0\x02".to_vec();
    header.extend(RATE.to_le_bytes());
    header.resize(30, 0);
    let last = page(4, (SONG_SECONDS * RATE as f32) as i64, &[0; 200]);
    let file = File::create(path)?;
    file.write_all_at(&page(2, 0, &header), 0)?;
    file.write_all_at(&last, SONG_SIZE - last.len() as u64)
}
