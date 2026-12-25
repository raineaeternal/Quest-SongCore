//! The game's objects for a level. Loading needs none of them, see
//! `song_load_rs`.

use std::iter::repeat_n;
use std::ops::Deref;
use std::path::PathBuf;
use std::sync::{Arc, OnceLock};

use anyhow::{Context, Result, ensure};
use bs_cordl::GlobalNamespace::{
    AudioClipAsyncLoader, BeatmapBasicData, BeatmapLevel, ColorScheme, EnvironmentName,
    EnvironmentType, EnvironmentsListModel, FileDifficultyBeatmap, FileSystemBeatmapLevelData,
    FileSystemPreviewMediaData, SpriteAsyncLoader,
};
use bs_cordl::System::Collections::Generic::Dictionary_2;
use bs_cordl::Zenject::DiContainer;
use log::{error, warn};
use quest_hook::libil2cpp::{Gc, Il2CppArray, Il2CppString, NonNullGc, SafePtr};
use song_load_rs::Level;
use song_load_rs::info::{self, DifficultyInfo, Environments, Info, InfoVersion};

use crate::Str;
use crate::bridge::{LevelArgs, sc_new_level};
use crate::characteristics::Characteristics;
use crate::types::{
    BasicDataKey, Characteristic, CharacteristicDifficulty, Difficulty, GameplayType,
};
use crate::utils::{ExceptionText, color};
use crate::zenject;

/// A level that the game knows.
pub struct CustomLevel {
    level: Level,
    /// A `CustomBeatmapLevel`, which the level packs list.
    pub object: SafePtr<BeatmapLevel>,
    /// The difficulties that the game can play, as indices into the level's.
    playable: Vec<(CharacteristicDifficulty, usize)>,
    /// Made when the game first opens the level.
    data: OnceLock<SafePtr<FileSystemBeatmapLevelData>>,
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

    fn create_data(&self) -> Result<SafePtr<FileSystemBeatmapLevelData>> {
        let mut beatmaps =
            Dictionary_2::<CharacteristicDifficulty, Gc<FileDifficultyBeatmap>>::New_0()
                .exception_text()?;
        for &(key, index) in &self.playable {
            let map = &self.info.difficulties[index];
            let files = FileDifficultyBeatmap::New(self.file(&map.beatmap), self.file(&map.lightshow))
                .exception_text()?;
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

/// Makes [`CustomLevel`]s with the game's services.
pub struct LevelFactory {
    characteristics: Arc<Characteristics>,
    sprites: SafePtr<SpriteAsyncLoader>,
    clips: SafePtr<AudioClipAsyncLoader>,
    environments: SafePtr<EnvironmentsListModel>,
}

impl LevelFactory {
    /// `container` is the game's App container. Main thread.
    pub fn new(
        container: NonNullGc<DiContainer>,
        characteristics: Arc<Characteristics>,
    ) -> Result<Self> {
        let clips = AudioClipAsyncLoader::CreateDefault().exception_text()?;
        let clips = clips.as_nonnull().context("the audio clip loader is null")?;
        Ok(LevelFactory {
            characteristics,
            sprites: SafePtr::new(zenject::resolve(container)?),
            clips: SafePtr::new(clips),
            environments: SafePtr::new(zenject::resolve(container)?),
        })
    }

    /// Fails if the game could not play any of its difficulties.
    pub fn create(&self, level: Level) -> Result<CustomLevel> {
        let Level { info, .. } = &level;
        let environments = self.environments(&info.environments)?;
        let schemes = color_schemes(info)?;

        let mut playable = Vec::with_capacity(info.difficulties.len());
        let mut basic_data = Dictionary_2::<BasicDataKey, Gc<BeatmapBasicData>>::New_0()
            .exception_text()?;
        for (index, map) in info.difficulties.iter().enumerate() {
            let (key, rotates) = match self.key(map) {
                Ok(found) => found,
                Err(error) => {
                    warn!("Skipping a difficulty of {}: {error}", level.folder.display());
                    continue;
                }
            };
            if playable.iter().any(|&(other, _)| other == key) {
                warn!(
                    "Skipping a difficulty of {}: duplicate {} {:?}",
                    level.folder.display(),
                    map.characteristic,
                    map.difficulty
                );
                continue;
            }

            let environment = match info.environments {
                Environments::Listed(_) => map.environment,
                Environments::ByRotation { .. } => rotates.into(),
            };
            let environment = at(&environments, environment).with_context(|| {
                let count = environments.len();
                format!("environment index {environment} is out of range for {count} environments")
            })?;
            let data = BeatmapBasicData::New(
                map.jump_speed,
                map.jump_offset,
                EnvironmentName {
                    _environmentName: environment,
                },
                at(schemes.as_slice(), map.color_scheme).unwrap_or(Gc::null()),
                0,
                0,
                0,
                0,
                strings(&map.mappers),
                strings(&map.lighters),
            )
            .exception_text()?;
            let basic_key = BasicDataKey {
                gameplay_type: GameplayType::BEAT_SABER,
                characteristic: key.characteristic,
                difficulty: key.difficulty,
            };
            basic_data.Add(basic_key, data).exception_text()?;
            playable.push((key, index));
        }
        ensure!(!playable.is_empty(), "no usable difficulties");

        let args = LevelArgs {
            folder: Str::path(&level.folder),
            id: Il2CppString::new(&level.id),
            song_name: Il2CppString::new(&info.song_name),
            song_sub_name: Il2CppString::new(&info.song_sub_name),
            song_author: Il2CppString::new(&info.song_author),
            mappers: strings(&info.mappers),
            lighters: strings(&info.lighters),
            bpm: info.bpm,
            loudness: info.loudness,
            time_offset: info.time_offset,
            preview_start: info.preview_start,
            preview_duration: info.preview_duration,
            duration: level.duration,
            preview: self.preview(&level)?,
            basic_data,
        };
        // SAFETY: every reference in `args` is live and of the class C++ expects.
        let object = NonNullGc::new(unsafe { sc_new_level(&args) }).context("level is null")?;
        Ok(CustomLevel {
            level,
            object: SafePtr::new(object),
            playable,
            data: OnceLock::new(),
        })
    }

    /// The game's key for a difficulty, and whether it rotates.
    fn key(&self, map: &DifficultyInfo) -> Result<(CharacteristicDifficulty, bool)> {
        let name = &map.characteristic;
        let characteristic = self.characteristics.by_serialized_name(name);
        let characteristic =
            characteristic.with_context(|| format!("unknown characteristic '{name}'"))?;
        let difficulty = map.difficulty.context("unknown difficulty")?;
        let key = CharacteristicDifficulty {
            characteristic: Characteristic(characteristic.sorting_order),
            difficulty: Difficulty(difficulty as i32),
        };
        Ok((key, characteristic.contains_rotation_events))
    }

    /// Serialized names of the environments that difficulties have an index into.
    /// They belong to the game's assets, which stay loaded.
    fn environments(&self, environments: &Environments) -> Result<Vec<Gc<Il2CppString>>> {
        match environments {
            Environments::Listed(names) => names
                .iter()
                .map(|name| self.environment(name, EnvironmentType::Normal))
                .collect(),
            Environments::ByRotation { still, rotating } => Ok(vec![
                self.environment(still, EnvironmentType::Normal)?,
                self.environment(rotating, EnvironmentType::Circle)?,
            ]),
        }
    }

    /// The default if the game does not have the environment.
    fn environment(&self, name: &str, default: EnvironmentType) -> Result<Gc<Il2CppString>> {
        let mut environments = self.environments.as_weak();
        let mut info = environments
            .GetEnvironmentInfoBySerializedName(Il2CppString::new(name))
            .exception_text()?;
        if info.is_null() {
            info = environments
                .GetFirstEnvironmentInfoWithType(default)
                .exception_text()?;
        }
        Ok(info.as_ref().context("default environment is null")?._serializedName)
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

/// `None` if `index`, which comes from the level, is out of range.
fn at<T: Copy>(items: &[T], index: i32) -> Option<T> {
    items.get(usize::try_from(index).ok()?).copied()
}

fn strings(texts: &[String]) -> Gc<Il2CppArray<Gc<Il2CppString>>> {
    Il2CppArray::new(texts.iter().map(Il2CppString::new))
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
        color(song_load_rs::color::Color::WHITE),
        true,
        color(scheme.environment_0_boost),
        color(scheme.environment_1_boost),
        color(song_load_rs::color::Color::WHITE),
        color(scheme.obstacles),
    ).exception_text()
}
