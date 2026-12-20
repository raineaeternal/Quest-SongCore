//! Creates the level objects for a custom level.
//!
//! The C++ `LevelLoader` is a frozen copy kept for other mods. Change level
//! loading here.

use std::ffi::CString;
use std::io::ErrorKind;
use std::iter::repeat_n;
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::ptr::null_mut;
use std::sync::{Arc, LazyLock, RwLock};

use anyhow::{Context, Result, bail, ensure};
#[cfg(feature = "BeatmapSaveDataVersion4")]
use bs_cordl::BeatmapLevelSaveDataVersion4::AudioSaveData;
use bs_cordl::BeatmapLevelSaveDataVersion4::{
    BeatmapLevelSaveData, BeatmapLevelSaveData_ColorScheme, BeatmapLevelSaveData_DifficultyBeatmap,
};
#[cfg(feature = "BeatmapSaveDataVersion3")]
use bs_cordl::BeatmapSaveDataVersion3::BeatmapSaveData as BeatmapSaveDataV3;
#[cfg(feature = "BeatmapSaveDataVersion4")]
use bs_cordl::BeatmapSaveDataVersion4::{BeatmapSaveData as BeatmapSaveDataV4, LightshowSaveData};
#[cfg(any(feature = "BeatmapSaveDataVersion3", feature = "BeatmapSaveDataVersion4"))]
use bs_cordl::GlobalNamespace::BpmTimeProcessor;
use bs_cordl::GlobalNamespace::{
    AudioClipAsyncLoader, BeatmapBasicData, BeatmapCharacteristic, BeatmapDifficulty,
    BeatmapDifficultySerializedMethods, BeatmapLevel, ColorScheme, EnvironmentName,
    EnvironmentType, EnvironmentsListModel, FileDifficultyBeatmap, FileSystemBeatmapLevelData,
    FileSystemPreviewMediaData, GameplayType, PlayerSaveData_ColorScheme, SpriteAsyncLoader,
    StandardLevelInfoSaveData, StandardLevelInfoSaveData_DifficultyBeatmap,
};
use bs_cordl::System::Collections::Generic::Dictionary_2;
use bs_cordl::System::{ValueTuple_2, ValueTuple_3};
use bs_cordl::UnityEngine::Color;
#[cfg(any(feature = "BeatmapSaveDataVersion3", feature = "BeatmapSaveDataVersion4"))]
use bs_cordl::UnityEngine::JsonUtility;
use log::{error, warn};
#[cfg(any(feature = "BeatmapSaveDataVersion3", feature = "BeatmapSaveDataVersion4"))]
use quest_hook::libil2cpp::{Argument, Returned};
use quest_hook::libil2cpp::{
    ByRefMut, Gc, Il2CppArray, Il2CppString, NonNullGc, unsafe_impl_value_type, write_barrier,
};
use smallvec::{SmallVec, smallvec};
use song_load_rs::beatmap::BeatmapSource;
use song_load_rs::cache::{FileCache, SongCache};
use song_load_rs::details::{self, LevelDetails, SaveDataVersion};
use song_load_rs::hash::DifficultyFiles;
use song_load_rs::level::{self, LevelFiles};
use song_load_rs::{color, level::set_length};

use crate::bridge::{
    LevelArgs, sc_custom_save_data_v3, sc_custom_save_data_v4, sc_new_level,
};
use crate::characteristics;
use crate::config::CONFIG;
#[cfg(any(feature = "BeatmapSaveDataVersion3", feature = "BeatmapSaveDataVersion4"))]
use crate::utils::Class;
use crate::utils::{ExceptionText, Strings, call_static, cast};

const CACHE_FILE: &str =
    "/sdcard/ModData/com.beatgames.beatsaber/Mods/SongCore/CachedSongData.json";

pub static CACHE: LazyLock<RwLock<FileCache>> =
    LazyLock::new(|| RwLock::new(FileCache::new(CACHE_FILE)));

/// Reads the song info cache, or starts a new file if it is missing or damaged.
pub fn load_cache() {
    let loaded = CACHE
        .write()
        .expect("the cache lock is never poisoned")
        .reload_cache();
    if let Err(error) = &loaded
        && error.kind() != ErrorKind::NotFound
    {
        error!("Failed to load the song info cache: {error}");
    }
    if !loaded.unwrap_or(false) {
        save_cache();
    }
}

pub fn save_cache() {
    let cache = CACHE.read().expect("the cache lock is never poisoned");
    if let Err(error) = cache.save_cache() {
        error!("Failed to save the song info cache: {error}");
    }
}

/// A level that was just created. Root `object` before keeping it.
pub struct LoadedLevel {
    pub id: String,
    /// Has the level's files, for the game to open by path.
    pub folder: PathBuf,
    /// A `CustomBeatmapLevel`.
    pub object: NonNullGc<BeatmapLevel>,
    /// The parts of the `Info.dat` that the C ABI hands to mods.
    pub info: LevelInfo,
}

/// The parts of an `Info.dat` that the C ABI hands to mods. The game's own
/// parsers have already accepted the file by the time this is made.
pub struct LevelInfo {
    /// The text of the `Info.dat`, for mods that read their own custom data.
    pub text: Arc<str>,
    pub version: SaveDataVersion,
    /// The requirements, colors and play flags in the custom data. `None` if
    /// it is malformed, which does not stop the level from loading.
    pub details: Option<LevelDetails>,
}

impl LevelInfo {
    /// Reads the `Info.dat` of `source`.
    pub fn read(source: &BeatmapSource) -> Result<Self> {
        Self::parse(&read_info(source)?)
    }

    fn parse(text: &str) -> Result<Self> {
        let version = if LevelFiles::is_v4(text) {
            SaveDataVersion::V4
        } else {
            SaveDataVersion::V3
        };
        let details = serde_json::from_str::<serde_json::Value>(text)
            .ok()
            .and_then(|doc| details::parse(&doc, version));
        Ok(LevelInfo {
            text: Arc::from(text),
            version,
            details,
        })
    }
}

/// `songcore_rs_loader`: the game objects loading needs.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Loader {
    sprites: Gc<SpriteAsyncLoader>,
    clips: Gc<AudioClipAsyncLoader>,
    environments: Gc<EnvironmentsListModel>,
}

// The game's dictionary keys. Modded characteristics are not variants of
// `bs_cordl`'s enum, so holding one in the generated tuples would be undefined
// behavior. These have the same layout and C# class, with plain integers.

#[repr(C)]
#[derive(Clone, Copy)]
struct DifficultyKey {
    characteristic: i32,
    difficulty: i32,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct BasicDataKey {
    gameplay: i32,
    characteristic: i32,
    difficulty: i32,
}

type GameDifficultyKey = ValueTuple_2<BeatmapCharacteristic, BeatmapDifficulty>;
type GameBasicDataKey = ValueTuple_3<GameplayType, BeatmapCharacteristic, BeatmapDifficulty>;

// SAFETY: a C# enum is its underlying `int`, and the tuples have these fields
// in this order.
unsafe_impl_value_type!(in quest_hook::libil2cpp for DifficultyKey => "System"."ValueTuple`2" {
    <GameDifficultyKey as quest_hook::libil2cpp::Type>::class()
});
unsafe_impl_value_type!(in quest_hook::libil2cpp for BasicDataKey => "System"."ValueTuple`3" {
    <GameBasicDataKey as quest_hook::libil2cpp::Type>::class()
});

type Beatmaps = Dictionary_2<DifficultyKey, Gc<FileDifficultyBeatmap>>;
pub type BasicData = Dictionary_2<BasicDataKey, Gc<BeatmapBasicData>>;

// Files

/// The names in a save data, as Rust strings. A null one is empty.
struct Names {
    song: String,
    cover: String,
    audio_data: Option<String>,
    difficulties: Vec<(String, String)>,
}

impl Names {
    /// `data._difficultyBeatmapSets` must not be null.
    fn v3(data: &StandardLevelInfoSaveData) -> Self {
        let name = |name: Gc<Il2CppString>| name.as_ref().map(Il2CppString::to_string_lossy);
        Names {
            song: name(data._songFilename).unwrap_or_default(),
            cover: name(data._coverImageFilename).unwrap_or_default(),
            audio_data: None,
            difficulties: data
                ._difficultyBeatmapSets
                .as_slice()
                .iter()
                .filter_map(Gc::as_ref)
                .filter_map(|set| set._difficultyBeatmaps.as_ref())
                .flat_map(|maps| maps.as_slice())
                .filter_map(Gc::as_ref)
                .map(|map| {
                    let beatmap = name(map._beatmapFilename).unwrap_or_default();
                    (beatmap, String::new())
                })
                .collect(),
        }
    }

    fn v4(
        data: &BeatmapLevelSaveData,
        maps: &[Gc<BeatmapLevelSaveData_DifficultyBeatmap>],
    ) -> Self {
        let name = |name: Gc<Il2CppString>| name.as_ref().map(Il2CppString::to_string_lossy);
        Names {
            song: name(data.audio.songFilename).unwrap_or_default(),
            cover: name(data.coverImageFilename).unwrap_or_default(),
            audio_data: Some(name(data.audio.audioDataFilename).unwrap_or_default()),
            difficulties: maps
                .iter()
                .filter_map(Gc::as_ref)
                .map(|map| {
                    (
                        name(map.beatmapDataFilename).unwrap_or_default(),
                        name(map.lightshowDataFilename).unwrap_or_default(),
                    )
                })
                .collect(),
        }
    }

    fn files<'a>(&'a self, source: &'a BeatmapSource) -> LevelFiles<'a> {
        LevelFiles {
            source,
            song: Path::new(&self.song),
            cover: Path::new(&self.cover),
            audio_data: self.audio_data.as_deref().map(Path::new),
            difficulties: self
                .difficulties
                .iter()
                .map(|(beatmap, lightshow)| DifficultyFiles {
                    beatmap: Path::new(beatmap),
                    lightshow: Path::new(lightshow),
                })
                .collect(),
        }
    }
}

/// The level hash, or `None` after logging why there is none.
pub fn level_hash(files: &LevelFiles) -> Option<String> {
    let location = files.source.get_real_path();
    let missing = |name: &Path| {
        let file = location.join(name);
        error!("Cannot hash missing file {}", file.display());
    };
    let hash = files.hash(&CACHE, missing)?;
    // A cached hash comes from a file on disk, so do not trust its length.
    if hash.len() != 40 {
        error!("Invalid cached hash for {}", location.display());
        return None;
    }
    Some(hash)
}

/// Checks the level's files and returns its ID.
fn level_id(files: &LevelFiles, wip: bool) -> Result<String> {
    if let Some(file) = files.missing_file() {
        bail!("missing level file '{}'", file.display());
    }
    let hash = level_hash(files).context("could not hash the level")?;
    let suffix = if wip { " WIP" } else { "" };
    Ok(format!("custom_level_{hash}{suffix}"))
}

/// The song's length, worked out from the map if the audio file does not say.
fn song_length(files: &LevelFiles, from_map: impl FnOnce() -> Result<f32>) -> f32 {
    files.length(&CACHE).unwrap_or_else(|| {
        let length = from_map().unwrap_or_else(|error| {
            warn!(
                "No length for {}, so it will be 0: {error:#}",
                files.source.get_real_path().display()
            );
            0.0
        });
        set_length(&CACHE, files.source, length);
        length
    })
}

fn read(source: &BeatmapSource, name: &Path) -> Result<String> {
    source
        .get_file_text(name)
        .with_context(|| source.get_real_path().join(name).display().to_string())
}

// Save data

fn read_info(source: &BeatmapSource) -> Result<String> {
    read(source, source.get_info_dat_name().context("no info.dat")?)
}

#[cfg(any(feature = "BeatmapSaveDataVersion3", feature = "BeatmapSaveDataVersion4"))]
fn from_json<T: Class>(json: &str) -> Result<NonNullGc<T>>
where
    Gc<T>: Argument + Returned,
{
    let parsed =
        JsonUtility::FromJson_Il2CppString0::<Gc<T>>(Il2CppString::new(json)).exception_text()?;
    parsed.ensure_nonnull().context("parsed JSON")
}

/// Parses a V2 or V3 Info.dat into a `CustomLevelInfoSaveDataV2`.
fn parse_v3(info: &str) -> Result<NonNullGc<StandardLevelInfoSaveData>> {
    let json = Il2CppString::new(info);
    let data = StandardLevelInfoSaveData::DeserializeFromJSONString(json).exception_text()?;
    ensure!(!data.is_null(), "save data is null");
    NonNullGc::new(unsafe { sc_custom_save_data_v3(data, json) }).context("custom save data is null")
}

/// Parses a V4 Info.dat into a `CustomBeatmapLevelSaveDataV4`.
fn parse_v4(info: &str) -> Result<NonNullGc<BeatmapLevelSaveData>> {
    let json = Il2CppString::new(info);
    // `JsonConvert.DeserializeObject(string, Type)`, by name: bs_cordl's
    // `JsonConvert` feature alone pulls in about 200 Newtonsoft types.
    let ty = <BeatmapLevelSaveData as quest_hook::libil2cpp::Type>::class()
        .ty()
        .reflection_object();
    let data: Gc<quest_hook::libil2cpp::Il2CppObject> = call_static(
        "Newtonsoft.Json",
        "JsonConvert",
        "DeserializeObject",
        (json, Gc::from(ty as *const _)),
    )
    .context("JsonConvert.DeserializeObject failed")?;
    let data: Gc<BeatmapLevelSaveData> = cast(data);
    ensure!(!data.is_null(), "save data is null");
    NonNullGc::new(unsafe { sc_custom_save_data_v4(data, json) }).context("custom save data is null")
}

pub fn save_data_v3(source: &BeatmapSource) -> Result<NonNullGc<StandardLevelInfoSaveData>> {
    parse_v3(&read_info(source)?)
}

pub fn save_data_v4(source: &BeatmapSource) -> Result<NonNullGc<BeatmapLevelSaveData>> {
    parse_v4(&read_info(source)?)
}

// Song length from the map

#[cfg(not(feature = "BeatmapSaveDataVersion3"))]
fn length_v3(_source: &BeatmapSource, _data: &StandardLevelInfoSaveData) -> Result<f32> {
    bail!("the BeatmapSaveDataVersion3 feature is off")
}

#[cfg(not(feature = "BeatmapSaveDataVersion4"))]
fn length_v4(_files: &LevelFiles) -> Result<f32> {
    bail!("the BeatmapSaveDataVersion4 feature is off")
}

/// `data._difficultyBeatmapSets` must not be null.
#[cfg(feature = "BeatmapSaveDataVersion3")]
fn length_v3(source: &BeatmapSource, data: &StandardLevelInfoSaveData) -> Result<f32> {
    // The hardest difficulty of the first set that has any.
    let name = data
        ._difficultyBeatmapSets
        .as_slice()
        .iter()
        .filter_map(Gc::as_ref)
        .filter_map(|set| set._difficultyBeatmaps.as_ref())
        .find_map(|maps| {
            maps.as_slice()
                .iter()
                .rev()
                .filter_map(Gc::as_ref)
                .filter_map(|map| map._beatmapFilename.as_ref())
                .map(Il2CppString::to_string_lossy)
                .find(|name| source.has_file(Path::new(name)))
        })
        .context("no difficulty files")?;
    let map = from_json::<BeatmapSaveDataV3>(&read(source, Path::new(&name))?)?;

    // A list's array has unused space at the end.
    let mut last_beat = 0.0;
    if let Some(notes) = map.colorNotes.as_ref()
        && let Some(items) = notes._items.as_ref()
    {
        let notes = items.as_slice().iter().take(notes._size as usize);
        last_beat = notes
            .filter_map(Gc::as_ref)
            .map(|note| note.b)
            .fold(last_beat, f32::max);
    }
    if let Some(events) = map.basicBeatmapEvents.as_ref()
        && let Some(items) = events._items.as_ref()
    {
        let events = items.as_slice().iter().take(events._size as usize);
        last_beat = events
            .filter_map(Gc::as_ref)
            .map(|event| event.b)
            .fold(last_beat, f32::max);
    }

    let tempo_changes = Gc::new(map.bpmEvents.clone().get_pointer_mut().cast());
    let mut tempo =
        BpmTimeProcessor::New_f32_IReadOnlyList_1_1(data._beatsPerMinute, tempo_changes)
            .exception_text()?;
    tempo.ConvertBeatToTime(last_beat).exception_text()
}

#[cfg(feature = "BeatmapSaveDataVersion4")]
fn length_v4(files: &LevelFiles) -> Result<f32> {
    let source = files.source;
    let difficulty = files
        .difficulties
        .iter()
        .find(|difficulty| source.has_file(difficulty.beatmap))
        .context("no difficulty files")?;
    let map = from_json::<BeatmapSaveDataV4>(&read(source, difficulty.beatmap)?)?;
    let mut last_beat = 0.0;
    if let Some(notes) = map.colorNotes.as_ref() {
        let notes = notes.as_slice().iter().filter_map(Gc::as_ref);
        last_beat = notes.map(|note| note.b).fold(last_beat, f32::max);
    }
    if source.has_file(difficulty.lightshow) {
        let lightshow = from_json::<LightshowSaveData>(&read(source, difficulty.lightshow)?)?;
        if let Some(events) = lightshow.basicEvents.as_ref() {
            let events = events.as_slice().iter().filter_map(Gc::as_ref);
            last_beat = events.map(|event| event.b).fold(last_beat, f32::max);
        }
    }

    let audio = read(source, files.audio_data.context("no audio data file")?)?;
    let mut tempo = BpmTimeProcessor::New_AudioSaveData2(from_json::<AudioSaveData>(&audio)?.into())
        .exception_text()?;
    tempo.ConvertBeatToTime(last_beat).exception_text()
}

// Colors

fn rgba(color: color::Rgba) -> Color {
    let [r, g, b, a] = color;
    Color { r, g, b, a }
}

fn copy(color: &Color) -> Color {
    rgba([color.r, color.g, color.b, color.a])
}

fn color_scheme_v3(scheme: &PlayerSaveData_ColorScheme) -> Result<Gc<ColorScheme>> {
    let white = || rgba([1.0; 4]);
    ColorScheme::New_Il2CppString_Il2CppString__cordl_bool_Il2CppString__cordl_bool__cordl_bool_Color_Color__cordl_bool_Color_Color_Color__cordl_bool_Color_Color_Color_Color1(
        scheme.colorSchemeId,
        Il2CppString::new(""),
        false,
        Il2CppString::new(""),
        false,
        true,
        copy(&scheme.saberAColor),
        copy(&scheme.saberBColor),
        true,
        copy(&scheme.environmentColor0),
        copy(&scheme.environmentColor1),
        white(),
        true,
        copy(&scheme.environmentColor0Boost),
        copy(&scheme.environmentColor1Boost),
        white(),
        copy(&scheme.obstaclesColor),
    ).exception_text()
}

/// `overrides` is whether the file predates separate override flags.
fn color_scheme_v4(
    scheme: &BeatmapLevelSaveData_ColorScheme,
    overrides: bool,
) -> Result<Gc<ColorScheme>> {
    let name = scheme.colorSchemeName;
    let white = || rgba([1.0; 4]);
    let parse = |hex: Gc<Il2CppString>| {
        let hex = hex.as_ref().map(Il2CppString::to_string_lossy);
        rgba(color::parse(&hex.unwrap_or_default()))
    };
    ColorScheme::New_Il2CppString_Il2CppString__cordl_bool_Il2CppString__cordl_bool__cordl_bool_Color_Color__cordl_bool_Color_Color_Color__cordl_bool_Color_Color_Color_Color1(
        name,
        name,
        true,
        name,
        false,
        overrides || scheme.overrideNotes,
        parse(scheme.saberAColor),
        parse(scheme.saberBColor),
        overrides || scheme.overrideLights,
        parse(scheme.environmentColor0),
        parse(scheme.environmentColor1),
        white(),
        true,
        parse(scheme.environmentColor0Boost),
        parse(scheme.environmentColor1Boost),
        white(),
        parse(scheme.obstaclesColor),
    ).exception_text()
}

/// Collects into a managed array, because the GC does not see Rust's heap.
fn color_schemes<T>(
    sources: SmallVec<[T; 4]>,
    create: impl Fn(T) -> Result<Gc<ColorScheme>>,
) -> Result<Gc<Il2CppArray<Gc<ColorScheme>>>> {
    let mut schemes = Il2CppArray::new(repeat_n(Gc::null(), sources.len()));
    for (index, source) in sources.into_iter().enumerate() {
        let scheme = create(source)?;
        if let Some(schemes) = schemes.as_mut() {
            schemes.set(index, scheme);
        }
    }
    Ok(schemes)
}

// Difficulties

/// What both Info.dat formats say about a difficulty.
struct Difficulty {
    characteristic: Gc<Il2CppString>,
    name: Gc<Il2CppString>,
    beatmap: Gc<Il2CppString>,
    lightshow: Gc<Il2CppString>,
    jump_speed: f32,
    jump_offset: f32,
    /// `None` picks the environment by whether the characteristic rotates.
    environment: Option<i32>,
    color_scheme: i32,
    mappers: Strings,
    lighters: Strings,
}

impl Difficulty {
    fn v3(
        characteristic: Gc<Il2CppString>,
        map: &StandardLevelInfoSaveData_DifficultyBeatmap,
        has_environments: bool,
    ) -> Self {
        Difficulty {
            characteristic,
            name: map._difficulty,
            beatmap: map._beatmapFilename,
            lightshow: Gc::null(),
            jump_speed: map._noteJumpMovementSpeed,
            jump_offset: map._noteJumpStartBeatOffset,
            environment: has_environments.then_some(map._environmentNameIdx),
            color_scheme: map._beatmapColorSchemeIdx,
            mappers: Gc::null(),
            lighters: Gc::null(),
        }
    }

    fn v4(map: &BeatmapLevelSaveData_DifficultyBeatmap) -> Self {
        Difficulty {
            characteristic: map.characteristic,
            name: map.difficulty,
            beatmap: map.beatmapDataFilename,
            lightshow: map.lightshowDataFilename,
            jump_speed: map.noteJumpMovementSpeed,
            jump_offset: map.noteJumpStartBeatOffset,
            environment: Some(map.environmentNameIdx),
            color_scheme: map.beatmapColorSchemeIdx,
            mappers: map.beatmapAuthors.mappers,
            lighters: map.beatmapAuthors.lighters,
        }
    }
}

/// Serialized environment names.
type Environments = SmallVec<[Gc<Il2CppString>; 4]>;

/// The difficulties added so far.
struct Difficulties<'a> {
    folder: &'a Path,
    environments: &'a [Gc<Il2CppString>],
    /// Not null.
    color_schemes: Gc<Il2CppArray<Gc<ColorScheme>>>,
    beatmaps: Gc<Beatmaps>,
    basic_data: Gc<BasicData>,
}

impl Difficulties<'_> {
    /// Adds a difficulty, or logs why it has to be skipped. Fails if the whole
    /// level is unusable.
    fn add(&mut self, map: Difficulty) -> Result<()> {
        let skip = |reason: String| {
            warn!(
                "Skipping a difficulty of {}: {reason}",
                self.folder.display()
            );
            Ok(())
        };

        let [characteristic_name, name, beatmap, lightshow] =
            [map.characteristic, map.name, map.beatmap, map.lightshow].map(|string| {
                let string = string.as_ref().map(Il2CppString::to_string_lossy);
                string.unwrap_or_default()
            });
        let Some(info) = characteristics::by_serialized_name(&characteristic_name) else {
            return skip(format!("unknown characteristic '{characteristic_name}'"));
        };
        let (characteristic, rotates) = (info.sorting_order, info.contains_rotation_events);

        let mut difficulty = BeatmapDifficulty::Easy;
        let parsed = BeatmapDifficultySerializedMethods::BeatmapDifficultyFromSerializedName(
            map.name,
            ByRefMut::new(&mut difficulty),
        )
        .exception_text()?;
        if !parsed {
            return skip(format!("unknown difficulty '{name}'"));
        }
        let difficulty = difficulty as i32;

        let beatmap_path = self.folder.join(&beatmap);
        if !beatmap_path.is_file() {
            return skip(format!("no file '{beatmap}'"));
        }
        let mut lightshow_path = PathBuf::new();
        if !lightshow.is_empty() {
            lightshow_path = self.folder.join(&lightshow);
            if !lightshow_path.is_file() {
                return skip(format!("no file '{lightshow}'"));
            }
        }

        let key = DifficultyKey {
            characteristic,
            difficulty,
        };
        if self.beatmaps.ContainsKey(key).exception_text()? {
            return skip(format!("duplicate {characteristic_name} '{name}'"));
        }

        let environment = map.environment.unwrap_or(rotates.into());
        let environment = usize::try_from(environment)
            .ok()
            .and_then(|index| self.environments.get(index))
            .with_context(|| {
                format!(
                    "environment index {environment} is out of range for {} environments",
                    self.environments.len()
                )
            })?;
        let color_scheme = usize::try_from(map.color_scheme)
            .ok()
            .and_then(|index| self.color_schemes.as_slice().get(index).copied())
            .unwrap_or(Gc::null());
        let [mappers, lighters] = [map.mappers, map.lighters].map(|names| {
            if names.is_null() {
                Il2CppArray::new([])
            } else {
                names
            }
        });

        self.beatmaps
            .Add(
                key,
                FileDifficultyBeatmap::New(
                    Il2CppString::new(beatmap_path.to_string_lossy()),
                    Il2CppString::new(lightshow_path.to_string_lossy()),
                )
                .exception_text()?,
            )
            .exception_text()?;
        self.basic_data
            .Add(
                BasicDataKey {
                    gameplay: GameplayType::BeatSaber as i32,
                    characteristic,
                    difficulty,
                },
                BeatmapBasicData::New(
                    map.jump_speed,
                    map.jump_offset,
                    EnvironmentName {
                        _environmentName: *environment,
                    },
                    color_scheme,
                    0,
                    0,
                    0,
                    0,
                    mappers,
                    lighters,
                )
                .exception_text()?,
            )
            .exception_text()?;
        Ok(())
    }

    fn level_data(
        &mut self,
        id: &str,
        song: &str,
        audio_data: Option<&str>,
    ) -> Result<Gc<FileSystemBeatmapLevelData>> {
        if self.basic_data._count == 0 {
            bail!("no usable difficulties");
        }
        let audio_data = audio_data.map_or_else(PathBuf::new, |name| self.folder.join(name));
        FileSystemBeatmapLevelData::New(
            Il2CppString::new(id),
            Il2CppString::new(self.folder.join(song).to_string_lossy()),
            Il2CppString::new(audio_data.to_string_lossy()),
            // The same C# class, spelled with the game's key.
            Gc::new(self.beatmaps.get_pointer_mut().cast()),
        )
        .exception_text()
    }
}

// Levels

impl Loader {
    /// The serialized name of the environment, or of the default if the game
    /// does not have it.
    fn environment(
        &self,
        name: Gc<Il2CppString>,
        default: EnvironmentType,
    ) -> Result<Gc<Il2CppString>> {
        let mut environments = self.environments;
        let mut info = environments
            .GetEnvironmentInfoBySerializedName(name)
            .exception_text()?;
        if info.is_null() {
            info = environments
                .GetFirstEnvironmentInfoWithType(default)
                .exception_text()?;
        }
        ensure!(!info.is_null(), "default environment is null");
        Ok(info._serializedName)
    }

    fn difficulties<'a>(
        &'a self,
        folder: &'a Path,
        environments: &'a [Gc<Il2CppString>],
        color_schemes: Gc<Il2CppArray<Gc<ColorScheme>>>,
    ) -> Result<Difficulties<'a>> {
        Ok(Difficulties {
            folder,
            environments,
            color_schemes,
            beatmaps: Beatmaps::New_0().exception_text()?,
            basic_data: BasicData::New_0().exception_text()?,
        })
    }

    fn preview(
        &self,
        folder: &Path,
        cover: Gc<Il2CppString>,
        song: Gc<Il2CppString>,
    ) -> Result<Gc<FileSystemPreviewMediaData>> {
        let folder = Il2CppString::new(folder.to_string_lossy());
        FileSystemPreviewMediaData::New(self.sprites, self.clips, folder, cover, song)
            .exception_text()
    }

    /// Loads the level at `path`, a folder or a zip.
    pub fn load(&self, path: &Path, wip: bool) -> Result<LoadedLevel> {
        let source = BeatmapSource::from_path(path)?;
        // Do not unpack a zip that is something else.
        source.get_info_dat_name().context("no info.dat")?;
        // TODO: Replace `FileSystemBeatmapLevelData` and `FileSystemPreviewMediaData`
        // with C++ custom types implementing `IBeatmapLevelData` and
        // `IPreviewMediaData` that read from a `BeatmapSource`. Then zips need no
        // unpacking.
        let unpack_folder = CONFIG
            .read()
            .expect("the config lock is never poisoned")
            .unpack_folder();
        let folder = source.unpack(&unpack_folder).context("cannot unpack")?;

        let info = read_info(&source)?;
        let level_info = LevelInfo::parse(&info)?;
        if LevelFiles::is_v4(&info) {
            self.load_v4(&source, &folder, wip, parse_v4(&info)?, level_info)
        } else {
            self.load_v3(&source, &folder, wip, parse_v3(&info)?, level_info)
        }
    }

    /// Creates the level from a V2 or V3 save data. `folder` has the files
    /// of `source`, for the game to open by path.
    pub fn load_v3(
        &self,
        source: &BeatmapSource,
        folder: &Path,
        wip: bool,
        data: NonNullGc<StandardLevelInfoSaveData>,
        info: LevelInfo,
    ) -> Result<LoadedLevel> {
        // Replace null fields, which other mods read later.
        // This copies the pointer, so it writes to the same object.
        let mut fields = data;
        let fields = &mut *fields;
        for name in [
            &mut fields._environmentName,
            &mut fields._allDirectionsEnvironmentName,
        ] {
            if name.is_null() {
                *name = Il2CppString::new("");
                write_barrier(name);
            }
        }
        if fields._environmentNames.is_null() {
            fields._environmentNames = Il2CppArray::new([]);
            write_barrier(&mut fields._environmentNames);
        }
        if fields._colorSchemes.is_null() {
            fields._colorSchemes = Il2CppArray::new([]);
            write_barrier(&mut fields._colorSchemes);
        }
        if fields._difficultyBeatmapSets.is_null() {
            fields._difficultyBeatmapSets = Il2CppArray::new([]);
            write_barrier(&mut fields._difficultyBeatmapSets);
        }

        let names = Names::v3(&data);
        let files = names.files(source);
        let id = level_id(&files, wip)?;
        let c_folder = CString::new(folder.as_os_str().as_bytes())?;

        // These names belong to the game's environment assets, which stay loaded.
        let has_environments = !data._environmentNames.is_empty();
        let environments: Environments = if has_environments {
            data._environmentNames
                .as_slice()
                .iter()
                .map(|name| self.environment(*name, EnvironmentType::Normal))
                .collect::<Result<_>>()?
        } else {
            smallvec![
                self.environment(data._environmentName, EnvironmentType::Normal)?,
                self.environment(data._allDirectionsEnvironmentName, EnvironmentType::Circle)?,
            ]
        };
        let schemes = data
            ._colorSchemes
            .as_slice()
            .iter()
            .filter_map(Gc::as_ref)
            .filter_map(|entry| entry.colorScheme.as_ref())
            .collect();
        let schemes = color_schemes(schemes, color_scheme_v3)?;

        let duration = song_length(&files, || length_v3(source, &data));

        let mut difficulties = self.difficulties(folder, &environments, schemes)?;
        let sets = data._difficultyBeatmapSets.as_slice();
        for set in sets.iter().filter_map(Gc::as_ref) {
            let Some(maps) = set._difficultyBeatmaps.as_ref() else {
                continue;
            };
            for map in maps.as_slice().iter().filter_map(Gc::as_ref) {
                let characteristic = set._beatmapCharacteristicName;
                difficulties.add(Difficulty::v3(characteristic, map, has_environments))?;
            }
        }
        let level_data = difficulties.level_data(&id, &names.song, None)?;

        let mut author = data._levelAuthorName;
        if author.is_null() {
            author = Il2CppString::new("");
        }

        let object = new_level(LevelArgs {
            folder: c_folder.as_ptr(),
            save_data_v2: data.into(),
            save_data_v4: Gc::null(),
            level_data,
            id: Il2CppString::new(&id),
            song_name: data._songName,
            song_sub_name: data._songSubName,
            song_author: data._songAuthorName,
            mappers: Il2CppArray::new([author]),
            lighters: Il2CppArray::new([]),
            bpm: data._beatsPerMinute,
            loudness: -6.0,
            time_offset: data._songTimeOffset,
            preview_start: data._previewStartTime,
            preview_duration: data._previewDuration,
            duration,
            preview: self.preview(folder, data._coverImageFilename, data._songFilename)?,
            basic_data: difficulties.basic_data,
        })?;
        Ok(LoadedLevel {
            id,
            folder: folder.to_owned(),
            object,
            info,
        })
    }

    /// Creates the level from a V4 save data. `folder` has the files
    /// of `source`, for the game to open by path.
    pub fn load_v4(
        &self,
        source: &BeatmapSource,
        folder: &Path,
        wip: bool,
        data: NonNullGc<BeatmapLevelSaveData>,
        info: LevelInfo,
    ) -> Result<LoadedLevel> {
        let maps = data
            .difficultyBeatmaps
            .as_ref()
            .context("no difficulties")?
            .as_slice();
        let names = Names::v4(&data, maps);
        let files = names.files(source);
        let id = level_id(&files, wip)?;
        let c_folder = CString::new(folder.as_os_str().as_bytes())?;

        let duration = song_length(&files, || length_v4(&files));

        // These names belong to the game's environment assets, which stay loaded.
        let environments: Environments = data
            .environmentNames
            .as_ref()
            .filter(|names| !names.is_empty())
            .context("a V4 map must declare at least one environment name")?
            .as_slice()
            .iter()
            .map(|name| self.environment(*name, EnvironmentType::Normal))
            .collect::<Result<_>>()?;
        let version = data.version.as_ref().map(Il2CppString::to_string_lossy);
        let overrides = level::has_legacy_color_overrides(&version.unwrap_or_default());
        let schemes = data.colorSchemes.as_ref().map(Il2CppArray::as_slice);
        let schemes = schemes
            .unwrap_or_default()
            .iter()
            .filter_map(Gc::as_ref)
            .collect();
        let schemes = color_schemes(schemes, |scheme| color_scheme_v4(scheme, overrides))?;

        let mut difficulties = self.difficulties(folder, &environments, schemes)?;
        // The save data keeps these names reachable.
        let mut mappers = SmallVec::<[_; 8]>::new();
        let mut lighters = SmallVec::<[_; 8]>::new();
        for map in maps.iter().filter_map(Gc::as_ref) {
            difficulties.add(Difficulty::v4(map))?;
            if let Some(names) = map.beatmapAuthors.mappers.as_ref() {
                mappers.extend_from_slice(names.as_slice());
            }
            if let Some(names) = map.beatmapAuthors.lighters.as_ref() {
                lighters.extend_from_slice(names.as_slice());
            }
        }
        let level_data = difficulties.level_data(&id, &names.song, names.audio_data.as_deref())?;

        let preview = data.songPreviewFilename.as_ref();
        let has_preview = preview.is_some_and(|name| !name.as_utf16().is_empty());
        let preview_song = if has_preview {
            data.songPreviewFilename
        } else {
            data.audio.songFilename
        };
        let object = new_level(LevelArgs {
            folder: c_folder.as_ptr(),
            save_data_v2: Gc::null(),
            save_data_v4: data.into(),
            level_data,
            id: Il2CppString::new(&id),
            song_name: data.song.title,
            song_sub_name: data.song.subTitle,
            song_author: data.song.author,
            mappers: Il2CppArray::new(mappers),
            lighters: Il2CppArray::new(lighters),
            bpm: data.audio.bpm,
            loudness: if data.audio.lufs == 0.0 {
                -6.0
            } else {
                data.audio.lufs
            },
            time_offset: 0.0,
            preview_start: data.audio.previewStartTime,
            preview_duration: data.audio.previewDuration,
            duration,
            preview: self.preview(folder, data.coverImageFilename, preview_song)?,
            basic_data: difficulties.basic_data,
        })?;
        Ok(LoadedLevel {
            id,
            folder: folder.to_owned(),
            object,
            info,
        })
    }
}

fn new_level(mut args: LevelArgs) -> Result<NonNullGc<BeatmapLevel>> {
    for string in [
        &mut args.song_name,
        &mut args.song_sub_name,
        &mut args.song_author,
    ] {
        if string.is_null() {
            *string = Il2CppString::new("");
        }
    }
    // SAFETY: every reference in `args` is live and of the class C++ expects.
    NonNullGc::new(unsafe { sc_new_level(&args) }).context("level is null")
}

/// Unwraps for C++, logging an error and returning null.
pub fn or_log<T>(folder: &Path, result: Result<NonNullGc<T>>) -> *mut T {
    match result {
        Ok(object) => object.as_gc().get_pointer_mut(),
        Err(error) => {
            warn!("Cannot load {}: {error:#}", folder.display());
            null_mut()
        }
    }
}
