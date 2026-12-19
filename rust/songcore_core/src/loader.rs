//! Creates the level objects for a custom level.

use std::iter::repeat_n;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use anyhow::{Context, Result, bail, ensure};
use bs_cordl::BeatmapLevelSaveDataVersion4::{
    AudioSaveData, BeatmapLevelSaveData, BeatmapLevelSaveData_ColorScheme,
    BeatmapLevelSaveData_DifficultyBeatmap,
};
use bs_cordl::BeatmapSaveDataVersion3::BeatmapSaveData as BeatmapSaveDataV3;
use bs_cordl::BeatmapSaveDataVersion4::{BeatmapSaveData as BeatmapSaveDataV4, LightshowSaveData};
use bs_cordl::GlobalNamespace::{
    AudioClipAsyncLoader, BeatmapBasicData, BeatmapCharacteristic, BeatmapDifficulty,
    BeatmapDifficultySerializedMethods, BeatmapLevel, BpmTimeProcessor, ColorScheme,
    EnvironmentName, EnvironmentType, EnvironmentsListModel, FileDifficultyBeatmap,
    FileSystemBeatmapLevelData, FileSystemPreviewMediaData, GameplayType,
    PlayerSaveData_ColorScheme, PlayerSensitivityFlag, SpriteAsyncLoader,
    StandardLevelInfoSaveData, StandardLevelInfoSaveData_DifficultyBeatmap,
};
use bs_cordl::Newtonsoft::Json::JsonConvert;
use bs_cordl::System::Collections::Generic::Dictionary_2;
use bs_cordl::System::{ValueTuple_2, ValueTuple_3};
use bs_cordl::UnityEngine::{Color, JsonUtility};
use log::warn;
use quest_hook::libil2cpp::{
    Argument, ByRefMut, Gc, Il2CppArray, Il2CppString, Returned, SafePtr,
    unsafe_impl_value_type, write_barrier,
};
use serde_json::Value;
use smallvec::{SmallVec, smallvec};
use song_load_rs::beatmap::BeatmapSource;
use song_load_rs::details::{self, LevelDetails, SaveDataVersion};
use song_load_rs::hash::DifficultyFiles;
use song_load_rs::level::{self, LevelFiles, set_length};
use song_load_rs::color;

use crate::characteristics;
use crate::state::{self, CACHE};
use crate::types::BeatmapKey;
use crate::util::{Class, ExceptionText, Strings, read_or_empty};

/// The parsed Info.dat a level came from.
pub enum SaveData {
    V3(SafePtr<StandardLevelInfoSaveData>),
    V4(SafePtr<BeatmapLevelSaveData>),
}

/// A level that was just created. The GC does not see Rust's heap, so it keeps
/// its objects only in a `SafePtr`.
pub struct CustomLevel {
    /// Where it was loaded from, a folder or a zip.
    pub path: PathBuf,
    /// Has the level's files, for the game to open by path.
    pub folder: PathBuf,
    pub wip: bool,
    pub hash: String,
    pub level_id: String,
    pub level: SafePtr<BeatmapLevel>,
    pub level_data: SafePtr<FileSystemBeatmapLevelData>,
    pub save_data: SaveData,
    /// The Info.dat text, for mods that read their own custom data.
    pub info: Arc<str>,
    pub details: Option<LevelDetails>,
}

impl CustomLevel {
    pub fn level(&self) -> Gc<BeatmapLevel> {
        self.level.as_weak()
    }

    pub fn song_name(&self) -> Vec<u16> {
        self.level
            .songName
            .as_ref()
            .map(|name| name.as_utf16().to_vec())
            .unwrap_or_default()
    }

    pub fn version(&self) -> SaveDataVersion {
        match self.save_data {
            SaveData::V3(_) => SaveDataVersion::V3,
            SaveData::V4(_) => SaveDataVersion::V4,
        }
    }

    /// Info.dat details for `key`'s characteristic and difficulty, found by
    /// the characteristic's serialized name.
    pub fn difficulty_details(&self, key: &BeatmapKey) -> Option<&details::DifficultyDetails> {
        let characteristic = characteristics::by_characteristic(key.characteristic)?;
        self.details
            .as_ref()?
            .difficulty(&characteristic.serialized_name, key.difficulty.0)
    }

    /// `BeatmapLevel.GetEnvironmentName` for `key`'s difficulty.
    pub fn environment_name(&self, key: &BeatmapKey) -> String {
        let data: Option<Gc<BeatmapBasicData>> = crate::util::call_on(
            self.level(),
            "GetDifficultyBeatmapData",
            (key.gameplay_type, key.characteristic, key.difficulty),
        );
        data.and_then(|data| data.as_ref().map(|data| read_or_empty(data.environmentName._environmentName)))
            .unwrap_or_default()
    }
}

/// The game objects loading needs.
pub struct Loader {
    sprites: SafePtr<SpriteAsyncLoader>,
    clips: SafePtr<AudioClipAsyncLoader>,
    environments: SafePtr<EnvironmentsListModel>,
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
struct BasicDataKey {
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
type BasicData = Dictionary_2<BasicDataKey, Gc<BeatmapBasicData>>;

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
        log::error!("Cannot hash missing file {}", file.display());
    };
    let hash = files.hash(&CACHE, missing)?;
    // A cached hash comes from a file on disk, so do not trust its length.
    if hash.len() != 40 {
        log::error!("Invalid cached hash for {}", location.display());
        return None;
    }
    Some(hash)
}

/// Checks the level's files and returns its hash and ID.
fn level_id(files: &LevelFiles, wip: bool) -> Result<(String, String)> {
    if let Some(file) = files.missing_file() {
        bail!("missing level file '{}'", file.display());
    }
    let hash = level_hash(files).context("could not hash the level")?;
    let suffix = if wip { " WIP" } else { "" };
    let id = format!("{}{hash}{suffix}", crate::CUSTOM_LEVEL_PREFIX);
    Ok((hash, id))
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

fn from_json<T: Class>(json: &str) -> Result<Gc<T>>
where
    Gc<T>: Argument + Returned,
{
    let parsed =
        JsonUtility::FromJson_Il2CppString0::<Gc<T>>(Il2CppString::new(json)).exception_text()?;
    ensure!(!parsed.is_null(), "parsed JSON is null");
    Ok(parsed)
}

/// Defaults a missing alpha to 1 for V2 color schemes, as PC SongCore does.
/// The game reads a missing alpha as 0, which leaves grouped lights unlit.
fn default_missing_alpha(data: &StandardLevelInfoSaveData, doc: &Value) {
    let Some(schemes) = doc.get("_colorSchemes").and_then(Value::as_array) else {
        return;
    };
    let Some(saved) = data._colorSchemes.as_ref() else {
        return;
    };
    for (json, mut entry) in schemes.iter().zip(saved.as_slice().iter().copied()) {
        let Some(mut scheme) = entry.as_mut().map(|entry| entry.colorScheme) else {
            continue;
        };
        let Some(scheme) = scheme.as_mut() else {
            continue;
        };
        let Some(json) = json.get("colorScheme").filter(|json| json.is_object()) else {
            continue;
        };
        let fix = |name: &str, color: &mut Color| {
            let color_json = json.get(name).and_then(Value::as_object);
            if color_json.is_some_and(|color| !color.contains_key("a")) {
                color.a = 1.0;
            }
        };
        fix("saberAColor", &mut scheme.saberAColor);
        fix("saberBColor", &mut scheme.saberBColor);
        fix("environmentColor0", &mut scheme.environmentColor0);
        fix("environmentColor1", &mut scheme.environmentColor1);
        fix("environmentColor0Boost", &mut scheme.environmentColor0Boost);
        fix("environmentColor1Boost", &mut scheme.environmentColor1Boost);
        fix("obstaclesColor", &mut scheme.obstaclesColor);
    }
}

/// Parses a V2 or V3 Info.dat.
fn parse_v3(info: &str) -> Result<(Gc<StandardLevelInfoSaveData>, Value)> {
    let json = Il2CppString::new(info);
    let data = StandardLevelInfoSaveData::DeserializeFromJSONString(json).exception_text()?;
    ensure!(!data.is_null(), "save data is null");
    let doc: Value = serde_json::from_str(info).context("Info.dat is not valid JSON")?;
    default_missing_alpha(&data, &doc);
    Ok((data, doc))
}

/// Parses a V4 Info.dat.
fn parse_v4(info: &str) -> Result<(Gc<BeatmapLevelSaveData>, Value)> {
    let json = Il2CppString::new(info);
    let data = JsonConvert::DeserializeObject_Il2CppString3::<Gc<BeatmapLevelSaveData>>(json)
        .exception_text()?;
    ensure!(!data.is_null(), "save data is null");
    let doc: Value = serde_json::from_str(info).context("Info.dat is not valid JSON")?;
    Ok((data, doc))
}

// Song length from the map

/// `data._difficultyBeatmapSets` must not be null.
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
    let mut tempo = BpmTimeProcessor::New_AudioSaveData2(from_json::<AudioSaveData>(&audio)?)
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

/// What a `BeatmapLevel` is made of.
struct LevelArgs {
    id: Gc<Il2CppString>,
    song_name: Gc<Il2CppString>,
    song_sub_name: Gc<Il2CppString>,
    song_author: Gc<Il2CppString>,
    mappers: Strings,
    lighters: Strings,
    bpm: f32,
    loudness: f32,
    time_offset: f32,
    preview_start: f32,
    preview_duration: f32,
    duration: f32,
    preview: Gc<FileSystemPreviewMediaData>,
    basic_data: Gc<BasicData>,
}

// Levels

impl Loader {
    /// `None` if any of them is missing.
    pub fn new(
        sprites: Gc<SpriteAsyncLoader>,
        environments: Gc<EnvironmentsListModel>,
    ) -> Option<Self> {
        let clips = AudioClipAsyncLoader::CreateDefault().ok()?;
        if sprites.is_null() || environments.is_null() || clips.is_null() {
            return None;
        }
        Some(Self {
            sprites: SafePtr::new(sprites),
            clips: SafePtr::new(clips),
            environments: SafePtr::new(environments),
        })
    }

    /// The serialized name of the environment, or of the default if the game
    /// does not have it.
    fn environment(
        &self,
        name: Gc<Il2CppString>,
        default: EnvironmentType,
    ) -> Result<Gc<Il2CppString>> {
        let mut environments = self.environments.as_weak();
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
        FileSystemPreviewMediaData::New(self.sprites.as_weak(), self.clips.as_weak(), folder, cover, song)
            .exception_text()
    }

    /// Loads the level at `path`, a folder or a zip.
    pub fn load(&self, path: &Path, wip: bool) -> Result<CustomLevel> {
        let source = BeatmapSource::from_path(path)?;
        // Do not unpack a zip that is something else.
        source.get_info_dat_name().context("no info.dat")?;
        // TODO: Replace `FileSystemBeatmapLevelData` and `FileSystemPreviewMediaData`
        // with custom types implementing `IBeatmapLevelData` and
        // `IPreviewMediaData` that read from a `BeatmapSource`. Then zips need no
        // unpacking.
        let unpack_folder = state::config().unpack_folder();
        let folder = source.unpack(&unpack_folder).context("cannot unpack")?;

        let info = read_info(&source)?;
        if LevelFiles::is_v4(&info) {
            let (data, doc) = parse_v4(&info)?;
            self.load_v4(&source, &folder, wip, data, &info, &doc)
        } else {
            let (data, doc) = parse_v3(&info)?;
            self.load_v3(&source, &folder, wip, data, &info, &doc)
        }
    }

    /// Creates the level from a V2 or V3 save data. `folder` has the files
    /// of `source`, for the game to open by path.
    fn load_v3(
        &self,
        source: &BeatmapSource,
        folder: &Path,
        wip: bool,
        save_data: Gc<StandardLevelInfoSaveData>,
        info: &str,
        doc: &Value,
    ) -> Result<CustomLevel> {
        ensure!(!save_data.is_null(), "save data is null");
        let mut data = save_data;

        // Replace null fields, which other mods read later.
        let fields = &mut *data;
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
        let (hash, id) = level_id(&files, wip)?;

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

        let level = new_level(LevelArgs {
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
        Ok(CustomLevel {
            path: source.get_real_path().to_owned(),
            folder: folder.to_owned(),
            wip,
            hash,
            level_id: id,
            level: SafePtr::new(level),
            level_data: SafePtr::new(level_data),
            save_data: SaveData::V3(SafePtr::new(data)),
            info: info.into(),
            details: details::parse(doc, SaveDataVersion::V3),
        })
    }

    /// Creates the level from a V4 save data. `folder` has the files
    /// of `source`, for the game to open by path.
    fn load_v4(
        &self,
        source: &BeatmapSource,
        folder: &Path,
        wip: bool,
        save_data: Gc<BeatmapLevelSaveData>,
        info: &str,
        doc: &Value,
    ) -> Result<CustomLevel> {
        ensure!(!save_data.is_null(), "save data is null");
        let data = save_data;
        let maps = data
            .difficultyBeatmaps
            .as_ref()
            .context("no difficulties")?
            .as_slice();
        let names = Names::v4(&data, maps);
        let files = names.files(source);
        let (hash, id) = level_id(&files, wip)?;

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
        let level = new_level(LevelArgs {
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
        Ok(CustomLevel {
            path: source.get_real_path().to_owned(),
            folder: folder.to_owned(),
            wip,
            hash,
            level_id: id,
            level: SafePtr::new(level),
            level_data: SafePtr::new(level_data),
            save_data: SaveData::V4(SafePtr::new(data)),
            info: info.into(),
            details: details::parse(doc, SaveDataVersion::V4),
        })
    }
}

fn new_level(mut args: LevelArgs) -> Result<Gc<BeatmapLevel>> {
    for string in [
        &mut args.song_name,
        &mut args.song_sub_name,
        &mut args.song_author,
    ] {
        if string.is_null() {
            *string = Il2CppString::new("");
        }
    }
    let level = BeatmapLevel::New(
        -1,
        false,
        args.id,
        args.song_name,
        args.song_sub_name,
        args.song_author,
        args.mappers,
        args.lighters,
        args.bpm,
        args.loudness,
        args.time_offset,
        args.preview_start,
        args.preview_duration,
        args.duration,
        PlayerSensitivityFlag::Safe,
        Gc::new(args.preview.get_pointer_mut().cast()),
        // The same C# class, spelled with the game's key.
        Gc::new(args.basic_data.get_pointer_mut().cast()),
    )
    .exception_text()?;
    ensure!(!level.is_null(), "level is null");
    Ok(level)
}
