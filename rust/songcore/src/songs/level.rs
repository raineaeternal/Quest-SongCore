//! The game's objects for a level. Loading needs none of them, see
//! `song_load_rs`.

use std::iter::repeat_n;
use std::ops::Deref;
use std::path::PathBuf;
use std::sync::{Arc, OnceLock};

use anyhow::{Context, Result, ensure};
use beatmap_models::v4::DifficultyCustomData;
use bs_cordl::GlobalNamespace::{
    AudioClipAsyncLoader, BeatmapBasicData, ColorScheme, EnvironmentName,
    EnvironmentsListModel, FileDifficultyBeatmap, FileSystemBeatmapLevelData,
    FileSystemPreviewMediaData, GameplayType, SpriteAsyncLoader,
};
use bs_cordl::System::Collections::Generic::Dictionary_2;
use bs_cordl::System::ValueTuple_2;
use bs_cordl::Zenject::DiContainer;
use log::{error, warn};
use quest_hook::libil2cpp::{Gc, Il2CppArray, Il2CppString, NonNullGc, SafePtr};
use song_load_rs::Level;
use song_load_rs::info::{self, Info, InfoVersion};

use super::game::Game;
use crate::beatmap::GameLevel;
use crate::bridge::BasicDataKey;
use crate::characteristics::Characteristics;
use crate::runtime::assert_background_thread;
use crate::types::{Characteristic, Difficulty};
use crate::utils::{ExceptionText, color};
use crate::zenject;

/// A level that the game knows.
pub struct CustomLevel {
    level: Level,
    /// A `CustomBeatmapLevel`, which the level packs list.
    pub object: SafePtr<GameLevel>,
    /// The difficulties that the game can play. The level may have more.
    playable: Vec<PlayableDifficulty>,
    /// What it was created with.
    game: Arc<Game>,
    /// Made when the game first opens the level.
    data: OnceLock<SafePtr<FileSystemBeatmapLevelData>>,
}

/// A difficulty that the game can play, and its files.
struct PlayableDifficulty {
    characteristic: Characteristic,
    difficulty: Difficulty,
    /// A file name in the level's folder.
    beatmap: String,
    /// As `beatmap`. Empty if it has none.
    lightshow: String,
}

impl Deref for CustomLevel {
    type Target = Level;

    fn deref(&self) -> &Level {
        &self.level
    }
}

impl AsRef<Level> for CustomLevel {
    fn as_ref(&self) -> &Level {
        &self.level
    }
}

impl CustomLevel {
    /// Whether this can stay as it is with `game`, if the level's files did not change. It cannot if
    /// a mod has registered or removed one of its characteristics.
    pub(super) fn can_reuse(&self, game: &Game) -> bool {
        let mut names = self.info.difficulties.iter().map(|map| &map.characteristic);
        names.all(|name| self.game.has_same_characteristic(game, name))
    }

    /// The `IBeatmapLevelData`, which names the files to play. Null after logging
    /// an error.
    pub fn data(&self) -> Gc<FileSystemBeatmapLevelData> {
        if let Some(data) = self.data.get() {
            return data.as_gc();
        }
        match self.create_data() {
            // Another thread may have been first.
            Ok(data) => self.data.get_or_init(|| data).as_gc(),
            Err(error) => {
                error!("Cannot open {}: {error:#}", self.folder.display());
                Gc::null()
            }
        }
    }

    /// An empty name is no file.
    fn file(&self, name: &str) -> Gc<Il2CppString> {
        let path = if name.is_empty() {
            PathBuf::new()
        } else {
            self.folder.join(name)
        };
        Il2CppString::new(path.to_string_lossy())
    }

    /// Only names the files. The game reads them when it plays the level.
    fn create_data(&self) -> Result<SafePtr<FileSystemBeatmapLevelData>> {
        type Key = ValueTuple_2<Characteristic, Difficulty>;
        let mut beatmaps = Dictionary_2::<Key, Gc<FileDifficultyBeatmap>>::New_0().exception_text()?;
        for map in &self.playable {
            let files = FileDifficultyBeatmap::New(self.file(&map.beatmap), self.file(&map.lightshow))
                .exception_text()?;
            let mut key = Key::default();
            key.Item1 = map.characteristic;
            key.Item2 = map.difficulty;
            beatmaps.Add(key, files).exception_text()?;
        }
        let data = FileSystemBeatmapLevelData::New(
            Il2CppString::new(&self.id),
            self.file(&self.info.song_file),
            self.file(self.info.audio_data_file.as_deref().unwrap_or_default()),
            // The same C# class, spelled with the game's enums.
            beatmaps.cast().context("beatmap dictionary")?,
        )
        .exception_text()?;
        let data = data.as_nonnull().context("the level data is null")?;
        Ok(SafePtr::new(data))
    }
}

/// One difficulty of a custom level, which a `BeatmapKey` refers to. From
/// [`SongLoader::difficulty`](super::SongLoader::difficulty).
///
/// For what the mapper set for that difficulty, such as its colors, saber count and requirements.
pub struct CustomDifficulty {
    pub level: Arc<CustomLevel>,
    /// The serialized name.
    pub characteristic: String,
    pub(super) difficulty: Difficulty,
}

impl CustomDifficulty {
    /// `None` if the level's `Info.dat` says nothing about it.
    pub fn details(&self) -> Option<&DifficultyCustomData> {
        self.level.difficulty_details(&self.characteristic, self.difficulty.in_info()?)
    }
}

/// Makes [`CustomLevel`]s with the game's services.
pub struct LevelFactory {
    sprites: SafePtr<SpriteAsyncLoader>,
    clips: SafePtr<AudioClipAsyncLoader>,
    environments: SafePtr<EnvironmentsListModel>,
}

impl LevelFactory {
    /// `container` is the game's App container. Main thread.
    pub fn new(container: NonNullGc<DiContainer>) -> Result<Self> {
        let clips = AudioClipAsyncLoader::CreateDefault().exception_text()?;
        let clips = clips.as_nonnull().context("the audio clip loader is null")?;
        Ok(LevelFactory {
            sprites: SafePtr::new(zenject::resolve(container)?),
            clips: SafePtr::new(clips),
            environments: SafePtr::new(zenject::resolve(container)?),
        })
    }

    pub(super) fn read_game(&self, characteristics: &Characteristics) -> Result<Game> {
        Game::read(self.environments.as_weak(), characteristics)
    }

    /// Fails if the game could not play any of its difficulties. Any thread but the main one,
    /// where creating many would drop frames.
    pub(super) fn create(&self, level: Level, game: &Arc<Game>) -> Result<CustomLevel> {
        assert_background_thread();
        let Level { info, .. } = &level;
        let schemes = color_schemes(info)?;

        // The difficulties. One that the game cannot play is skipped, not the whole level.
        let mut skipped = Vec::new();
        let mut playable: Vec<PlayableDifficulty> = Vec::with_capacity(info.difficulties.len());
        let mut basic_data = Dictionary_2::<BasicDataKey, Gc<BeatmapBasicData>>::New_0()
            .exception_text()?;
        for map in &info.difficulties {
            let characteristic = match game.characteristic(&map.characteristic) {
                Ok(characteristic) => characteristic,
                Err(error) => {
                    skipped.push(error.to_string());
                    continue;
                }
            };
            let Some(difficulty) = map.difficulty else {
                skipped.push("unknown difficulty".to_owned());
                continue;
            };
            let difficulty = Difficulty::from(difficulty);
            let is_duplicate = playable.iter().any(|other| {
                other.characteristic == characteristic.value && other.difficulty == difficulty
            });
            if is_duplicate {
                skipped.push(format!("duplicate {} {:?}", map.characteristic, map.difficulty));
                continue;
            }

            let environment = game.environment(&info.environments, map, characteristic.rotation)?;
            // Null if the index is out of range, as for a map without one.
            let scheme = usize::try_from(map.color_scheme).ok();
            let scheme = scheme.and_then(|index| schemes.as_slice().get(index));
            let data = BeatmapBasicData::New(
                map.jump_speed,
                map.jump_offset,
                EnvironmentName {
                    _environmentName: Il2CppString::new(environment),
                },
                scheme.copied().unwrap_or_default(),
                0,
                0,
                0,
                0,
                Il2CppArray::new(map.mappers.iter().map(Il2CppString::new)),
                Il2CppArray::new(map.lighters.iter().map(Il2CppString::new)),
            )
            .exception_text()?;
            let mut basic_key = BasicDataKey::default();
            basic_key.Item1 = GameplayType::BeatSaber;
            basic_key.Item2 = characteristic.value;
            basic_key.Item3 = difficulty;
            basic_data.Add(basic_key, data).exception_text()?;
            playable.push(PlayableDifficulty {
                characteristic: characteristic.value,
                difficulty,
                beatmap: map.beatmap.clone(),
                lightshow: map.lightshow.clone(),
            });
        }
        let skipped = skipped.join(", ");
        ensure!(!playable.is_empty(), "no usable difficulties: {skipped}");
        if !skipped.is_empty() {
            warn!("Skipping difficulties of {}: {skipped}", level.folder.display());
        }

        let object = GameLevel::new(&level, self.preview(&level)?, basic_data)?;
        Ok(CustomLevel {
            level,
            object: object.into_safe_ptr(),
            playable,
            game: game.clone(),
            data: OnceLock::new(),
        })
    }

    fn preview(&self, level: &Level) -> Result<Gc<FileSystemPreviewMediaData>> {
        FileSystemPreviewMediaData::New(
            self.sprites.as_gc(),
            self.clips.as_gc(),
            Il2CppString::new(level.folder.to_string_lossy()),
            Il2CppString::new(&level.info.cover_file),
            Il2CppString::new(&level.info.preview_file),
        )
        .exception_text()
    }
}

/// In a managed array, because the GC does not see Rust's heap.
fn color_schemes(info: &Info) -> Result<Gc<Il2CppArray<Gc<ColorScheme>>>> {
    let mut schemes = Il2CppArray::new(repeat_n(Gc::null(), info.color_schemes.len()));
    for (index, scheme) in info.color_schemes.iter().enumerate() {
        schemes.set(index, color_scheme(scheme, info.version)?);
    }
    Ok(schemes)
}

fn color_scheme(scheme: &info::ColorScheme, version: InfoVersion) -> Result<Gc<ColorScheme>> {
    // Only V4 schemes have a name to show.
    let named = version == InfoVersion::V4;
    let name = Il2CppString::new(if named { &scheme.name } else { "" });
    ColorScheme::New_Il2CppString_Il2CppString__cordl_bool_Il2CppString__cordl_bool__cordl_bool_Color_Color__cordl_bool_Color_Color_Color__cordl_bool_Color_Color_Color_Color1(
        Il2CppString::new(&scheme.name),
        name,
        named,
        name,
        false,
        scheme.override_notes,
        color(scheme.saber_a),
        color(scheme.saber_b),
        scheme.override_lights,
        color(scheme.environment_0),
        color(scheme.environment_1),
        color(song_load_rs::Color::WHITE),
        true,
        color(scheme.environment_0_boost),
        color(scheme.environment_1_boost),
        color(song_load_rs::Color::WHITE),
        color(scheme.obstacles),
    ).exception_text()
}
