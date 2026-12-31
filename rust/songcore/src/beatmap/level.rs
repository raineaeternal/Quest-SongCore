//! One song in the game's menu.

use anyhow::{Context, Result};
use bs_cordl::GlobalNamespace::{BeatmapBasicData, BeatmapLevel, FileSystemPreviewMediaData};
use bs_cordl::System::Collections::Generic::Dictionary_2;
use quest_hook::libil2cpp::{Gc, Il2CppArray, Il2CppString, NonNullGc};
use song_load_rs::Level;

use crate::bridge::{BasicDataKey, LevelArgs, sc_new_level};
use crate::{CUSTOM_LEVEL_PREFIX, Str};

game_class! {
    /// A song as the menu lists it: its names, authors, BPM, cover and difficulties. It may be a
    /// custom level or one of the game's.
    ///
    /// `LevelFactory` makes one for each custom level that it loads, and keeps it in
    /// [`CustomLevel::object`](crate::songs::CustomLevel::object). Hooks wrap the level that the game
    /// gives them, to ask whether it is custom or who made it.
    ///
    /// It does not have the level's folder or what its `Info.dat` says for SongCore. For those, get
    /// the [`CustomLevel`](crate::songs::CustomLevel) with
    /// [`SongLoader::level_of`](crate::songs::SongLoader::level_of).
    GameLevel => BeatmapLevel, "BeatmapLevel"
}

impl GameLevel {
    /// A `CustomBeatmapLevel` for `level`, which C++ creates. `preview` loads its cover and preview
    /// song when the menu needs them, and `basic_data` has the difficulties that can be played.
    pub fn new(
        level: &Level,
        preview: Gc<FileSystemPreviewMediaData>,
        basic_data: Gc<Dictionary_2<BasicDataKey, Gc<BeatmapBasicData>>>,
    ) -> Result<NonNullGc<Self>> {
        let info = &level.info;
        let args = LevelArgs {
            folder: Str::path(&level.folder),
            id: Il2CppString::new(&level.id),
            song_name: Il2CppString::new(&info.song_name),
            song_sub_name: Il2CppString::new(&info.song_sub_name),
            song_author: Il2CppString::new(&info.song_author),
            mappers: Il2CppArray::new(info.mappers.iter().map(Il2CppString::new)),
            lighters: Il2CppArray::new(info.lighters.iter().map(Il2CppString::new)),
            bpm: info.bpm,
            loudness: info.loudness,
            time_offset: info.time_offset,
            preview_start: info.preview_start,
            preview_duration: info.preview_duration,
            duration: level.duration,
            preview,
            basic_data,
        };
        // SAFETY: every reference in `args` is live and of the class C++ expects.
        let object = unsafe { sc_new_level(&args) };
        Self::of(object).as_nonnull().context("level is null")
    }

    /// The level ID. For a custom level that is `custom_level_` and the hash, and then ` WIP` for a
    /// WIP one. Playlists and leaderboards use it too. Empty if it has none.
    pub fn id(&self) -> String {
        self.levelID.as_ref().map(Il2CppString::to_string_lossy).unwrap_or_default()
    }

    /// Whether its ID is that of a custom level. It may not be loaded any more.
    pub fn is_custom(&self) -> bool {
        self.id().starts_with(CUSTOM_LEVEL_PREFIX)
    }

    /// Empty if it has none.
    pub fn song_author(&self) -> String {
        self.songAuthorName.as_ref().map(Il2CppString::to_string_lossy).unwrap_or_default()
    }

    /// The lighters, then the mappers, each name once. For the song list, which shows them after
    /// the song's author.
    pub fn lighters_and_mappers(&self) -> Vec<String> {
        let mut names = Vec::new();
        for list in [self.allLighters, self.allMappers] {
            let Some(list) = list.as_ref() else { continue };
            for name in list.as_slice() {
                let Some(name) = name.as_ref() else { continue };
                // V4 maps have them for each difficulty.
                let name = name.to_string_lossy();
                if !names.contains(&name) {
                    names.push(name);
                }
            }
        }
        names
    }
}
