//! Creates the level objects for a custom level folder.
//!
//! The C++ `LevelLoader` is a frozen copy kept for other mods. Change level
//! loading here.

use std::ffi::CString;
use std::fmt;
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::ptr::null_mut;
use std::sync::LazyLock;

use bs_cordl::BeatmapLevelSaveDataVersion4::{
    AudioSaveData, BeatmapLevelSaveData, BeatmapLevelSaveData_ColorScheme,
    BeatmapLevelSaveData_DifficultyBeatmap,
};
use bs_cordl::BeatmapSaveDataVersion3::BeatmapSaveData as BeatmapSaveDataV3;
use bs_cordl::BeatmapSaveDataVersion4::{BeatmapSaveData as BeatmapSaveDataV4, LightshowSaveData};
use bs_cordl::GlobalNamespace::{
    AudioClipAsyncLoader, BeatmapBasicData, BeatmapCharacteristic, BeatmapDifficulty,
    BeatmapDifficultySerializedMethods, BpmTimeProcessor, ColorScheme, EnvironmentName,
    EnvironmentType, EnvironmentsListModel, FileDifficultyBeatmap, FileSystemBeatmapLevelData,
    FileSystemPreviewMediaData, GameplayType, PlayerSaveData_ColorScheme, SpriteAsyncLoader,
    StandardLevelInfoSaveData, StandardLevelInfoSaveData_DifficultyBeatmap,
};
use bs_cordl::Newtonsoft::Json::JsonConvert;
use bs_cordl::System::Collections::Generic::{Dictionary_2, List_1};
use bs_cordl::System::{ValueTuple_2, ValueTuple_3};
use bs_cordl::UnityEngine::{Color, JsonUtility};
use quest_hook::libil2cpp::{
    Argument, ByRefMut, Gc, Il2CppArray, Il2CppException, Il2CppObject, Il2CppString, Returned,
    Type, unsafe_impl_value_type, write_barrier,
};
use song_load_rs::cache::Cache;
use song_load_rs::hash::DifficultyFiles;
use song_load_rs::level::{self, LevelFiles};
use song_load_rs::{color, level::set_length};

use crate::bridge::{
    LevelArgs, log_error, log_warning, sc_characteristic, sc_custom_save_data_v3,
    sc_custom_save_data_v4, sc_new_level,
};

pub static CACHE: LazyLock<Cache> = LazyLock::new(Cache::default);

/// `songcore_rs_loader`: the game objects loading needs.
#[repr(C)]
pub struct Loader {
    sprites: Gc<SpriteAsyncLoader>,
    clips: Gc<AudioClipAsyncLoader>,
    environments: Gc<EnvironmentsListModel>,
    /// `SongCore::Characteristics`, only passed back to C++.
    characteristics: Gc<Il2CppObject>,
}

/// Why a level cannot be loaded.
#[derive(Debug)]
pub struct Error(String);

pub type Result<T> = std::result::Result<T, Error>;

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl From<String> for Error {
    fn from(message: String) -> Self {
        Error(message)
    }
}

impl From<&str> for Error {
    fn from(message: &str) -> Self {
        Error(message.to_owned())
    }
}

impl From<Gc<Il2CppException>> for Error {
    fn from(exception: Gc<Il2CppException>) -> Self {
        Error(exception.to_string())
    }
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
type Strings = Gc<Il2CppArray<Gc<Il2CppString>>>;

/// Trait alias for what a class needs to be a generic method's argument.
trait Class: for<'a> Type<Held<'a> = Option<&'a mut Self>> + Sized + 'static {}
impl<T: for<'a> Type<Held<'a> = Option<&'a mut T>> + 'static> Class for T {}

// Reading managed objects

fn present<T>(object: Gc<T>, what: &str) -> Result<Gc<T>> {
    if object.is_null() {
        return Err(format!("{what} is null").into());
    }
    Ok(object)
}

fn text(string: Gc<Il2CppString>) -> String {
    string
        .as_ref()
        .map(Il2CppString::to_string_lossy)
        .unwrap_or_default()
}

/// An array's elements, or nothing if it is null.
fn elements<T: Class>(array: &Gc<Il2CppArray<Gc<T>>>) -> &[Gc<T>] {
    array.as_ref().map(|array| array.as_slice()).unwrap_or(&[])
}

/// An array's elements that are not null.
fn items<T: Class>(array: &Gc<Il2CppArray<Gc<T>>>) -> impl DoubleEndedIterator<Item = Gc<T>> {
    elements(array)
        .iter()
        .copied()
        .filter(|item| !item.is_null())
}

fn list_items<T: Class>(list: &Gc<List_1<Gc<T>>>) -> impl Iterator<Item = Gc<T>> {
    let (array, size) = match list.as_ref() {
        Some(list) => (elements(&list._items), list._size as usize),
        None => (&[][..], 0),
    };
    array
        .iter()
        .take(size)
        .copied()
        .filter(|item| !item.is_null())
}

// Creating managed objects

fn new_string(text: impl AsRef<str>) -> Gc<Il2CppString> {
    Il2CppString::new(text)
}

fn path_string(path: &Path) -> Gc<Il2CppString> {
    new_string(path.to_string_lossy())
}

fn c_path(path: &Path) -> Result<CString> {
    CString::new(path.as_os_str().as_bytes()).map_err(|error| error.to_string().into())
}

fn new_array<T: Class>(len: usize) -> Gc<Il2CppArray<Gc<T>>> {
    Il2CppArray::new((0..len).map(|_| Gc::null()))
}

/// Copies arrays into a new one.
///
/// The elements pass through Rust's heap, where the GC does not see them, so
/// `sources` must stay reachable until this returns.
fn concat(sources: &[Strings]) -> Strings {
    let all: Vec<_> = sources.iter().flat_map(elements).copied().collect();
    let mut array = new_array(all.len());
    if let Some(array) = array.as_mut() {
        for (index, item) in all.into_iter().enumerate() {
            array.set(index, item);
        }
    }
    array
}

/// Replaces a null field of the save data, which other mods read later.
fn default_to<T>(field: &mut Gc<T>, value: impl FnOnce() -> Gc<T>) {
    if field.is_null() {
        *field = value();
        write_barrier(field);
    }
}

fn or_empty(string: Gc<Il2CppString>) -> Gc<Il2CppString> {
    if string.is_null() {
        return new_string("");
    }
    string
}

// Files

/// The names in a save data, as Rust strings.
struct Names {
    song: String,
    cover: String,
    audio_data: Option<String>,
    difficulties: Vec<(String, String)>,
}

impl Names {
    fn v3(data: &StandardLevelInfoSaveData) -> Self {
        let sets = items(&data._difficultyBeatmapSets);
        Names {
            song: text(data._songFilename),
            cover: text(data._coverImageFilename),
            audio_data: None,
            difficulties: sets
                .flat_map(|set| {
                    items(&set._difficultyBeatmaps)
                        .map(|map| (text(map._beatmapFilename), String::new()))
                        .collect::<Vec<_>>()
                })
                .collect(),
        }
    }

    fn v4(data: &BeatmapLevelSaveData) -> Self {
        Names {
            song: text(data.audio.songFilename),
            cover: text(data.coverImageFilename),
            audio_data: Some(text(data.audio.audioDataFilename)),
            difficulties: items(&data.difficultyBeatmaps)
                .map(|map| {
                    (
                        text(map.beatmapDataFilename),
                        text(map.lightshowDataFilename),
                    )
                })
                .collect(),
        }
    }

    fn files<'a>(&'a self, folder: &'a Path) -> LevelFiles<'a> {
        LevelFiles {
            folder,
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
    let missing = |file: &Path| log_error(&format!("Cannot hash missing file {}", file.display()));
    let hash = files.hash(&CACHE, missing)?;
    // A cached hash comes from a file on disk, so do not trust its length.
    if hash.len() != 40 {
        log_error(&format!(
            "Invalid cached hash for {}",
            files.folder.display()
        ));
        return None;
    }
    Some(hash)
}

/// Checks the level's files and returns its ID.
fn level_id(files: &LevelFiles, wip: bool) -> Result<String> {
    if let Some(file) = files.missing_file() {
        return Err(format!("missing level file '{}'", file.display()).into());
    }
    let hash = level_hash(files).ok_or("could not hash the level")?;
    let suffix = if wip { " WIP" } else { "" };
    Ok(format!("custom_level_{hash}{suffix}"))
}

/// The song's length, worked out from the map if the audio file does not say.
fn song_length(files: &LevelFiles, from_map: impl FnOnce() -> Result<f32>) -> f32 {
    files.length(&CACHE).unwrap_or_else(|| {
        let length = from_map().unwrap_or_else(|error| {
            log_warning(&format!(
                "No length for {}, so it will be 0: {error}",
                files.folder.display()
            ));
            0.0
        });
        set_length(&CACHE, files.folder, length);
        length
    })
}

fn existing_file(folder: &Path, name: &str) -> Option<PathBuf> {
    (!name.is_empty())
        .then(|| folder.join(name))
        .filter(|path| path.is_file())
}

fn read(path: &Path) -> Result<String> {
    level::read_text(path).map_err(|error| format!("{}: {error}", path.display()).into())
}

// Save data

/// Reads the folder's Info.dat.
fn read_info(folder: &Path) -> Result<String> {
    read(&level::info_path(folder).ok_or("no info.dat")?)
}

fn from_json<T: Class>(json: &str) -> Result<Gc<T>>
where
    Gc<T>: Argument + Returned,
{
    let parsed = JsonUtility::FromJson_Il2CppString0::<Gc<T>>(new_string(json))?;
    present(parsed, "parsed JSON")
}

/// Parses a V2 or V3 Info.dat into a `CustomLevelInfoSaveDataV2`.
fn parse_v3(info: &str) -> Result<Gc<StandardLevelInfoSaveData>> {
    let json = new_string(info);
    let data = present(
        StandardLevelInfoSaveData::DeserializeFromJSONString(json)?,
        "save data",
    )?;
    let custom = unsafe { sc_custom_save_data_v3(data, json) };
    present(custom, "custom save data")
}

/// Parses a V4 Info.dat into a `CustomBeatmapLevelSaveDataV4`.
fn parse_v4(info: &str) -> Result<Gc<BeatmapLevelSaveData>> {
    let json = new_string(info);
    let data = present(
        JsonConvert::DeserializeObject_Il2CppString3::<Gc<BeatmapLevelSaveData>>(json)?,
        "save data",
    )?;
    let custom = unsafe { sc_custom_save_data_v4(data, json) };
    present(custom, "custom save data")
}

pub fn save_data_v3(folder: &Path) -> Result<Gc<StandardLevelInfoSaveData>> {
    parse_v3(&read_info(folder)?)
}

pub fn save_data_v4(folder: &Path) -> Result<Gc<BeatmapLevelSaveData>> {
    parse_v4(&read_info(folder)?)
}

// Song length from the map

fn length_v3(folder: &Path, data: &StandardLevelInfoSaveData) -> Result<f32> {
    // The hardest difficulty of the first set that has any.
    let path = items(&data._difficultyBeatmapSets)
        .find_map(|set| {
            items(&set._difficultyBeatmaps)
                .rev()
                .find_map(|map| existing_file(folder, &text(map._beatmapFilename)))
        })
        .ok_or("no difficulty files")?;
    let map = from_json::<BeatmapSaveDataV3>(&read(&path)?)?;

    let notes = list_items(&map.colorNotes).map(|note| note.b);
    let events = list_items(&map.basicBeatmapEvents).map(|event| event.b);
    let last_beat = notes.chain(events).fold(0.0, f32::max);

    let tempo_changes = Gc::new(map.bpmEvents.clone().get_pointer_mut().cast());
    let mut tempo =
        BpmTimeProcessor::New_f32_IReadOnlyList_1_1(data._beatsPerMinute, tempo_changes)?;
    Ok(tempo.ConvertBeatToTime(last_beat)?)
}

fn length_v4(folder: &Path, data: &BeatmapLevelSaveData) -> Result<f32> {
    let (path, lightshow) = items(&data.difficultyBeatmaps)
        .find_map(|map| {
            let path = existing_file(folder, &text(map.beatmapDataFilename))?;
            Some((path, text(map.lightshowDataFilename)))
        })
        .ok_or("no difficulty files")?;
    let map = from_json::<BeatmapSaveDataV4>(&read(&path)?)?;
    let last_note = items(&map.colorNotes)
        .map(|note| note.b)
        .fold(0.0, f32::max);

    let last_event = match existing_file(folder, &lightshow) {
        Some(path) => {
            let lightshow = from_json::<LightshowSaveData>(&read(&path)?)?;
            items(&lightshow.basicEvents)
                .map(|event| event.b)
                .fold(0.0, f32::max)
        }
        None => 0.0,
    };

    let audio = read(&folder.join(text(data.audio.audioDataFilename)))?;
    let mut tempo = BpmTimeProcessor::New_AudioSaveData2(from_json::<AudioSaveData>(&audio)?)?;
    Ok(tempo.ConvertBeatToTime(f32::max(last_note, last_event))?)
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
    Ok(ColorScheme::New_Il2CppString_Il2CppString__cordl_bool_Il2CppString__cordl_bool__cordl_bool_Color_Color__cordl_bool_Color_Color_Color__cordl_bool_Color_Color_Color_Color1(
        scheme.colorSchemeId,
        new_string(""),
        false,
        new_string(""),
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
    )?)
}

/// `overrides` is whether the file predates separate override flags.
fn color_scheme_v4(
    scheme: &BeatmapLevelSaveData_ColorScheme,
    overrides: bool,
) -> Result<Gc<ColorScheme>> {
    let name = scheme.colorSchemeName;
    let white = || rgba([1.0; 4]);
    let parse = |hex| rgba(color::parse(&text(hex)));
    Ok(ColorScheme::New_Il2CppString_Il2CppString__cordl_bool_Il2CppString__cordl_bool__cordl_bool_Color_Color__cordl_bool_Color_Color_Color__cordl_bool_Color_Color_Color_Color1(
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
    )?)
}

/// Collects into a managed array, because the GC does not see a `Vec`.
fn color_schemes<T>(
    sources: Vec<T>,
    create: impl Fn(T) -> Result<Gc<ColorScheme>>,
) -> Result<Gc<Il2CppArray<Gc<ColorScheme>>>> {
    let mut schemes = new_array(sources.len());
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
    beatmap: String,
    lightshow: String,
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
            beatmap: text(map._beatmapFilename),
            lightshow: String::new(),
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
            beatmap: text(map.beatmapDataFilename),
            lightshow: text(map.lightshowDataFilename),
            jump_speed: map.noteJumpMovementSpeed,
            jump_offset: map.noteJumpStartBeatOffset,
            environment: Some(map.environmentNameIdx),
            color_scheme: map.beatmapColorSchemeIdx,
            mappers: map.beatmapAuthors.mappers,
            lighters: map.beatmapAuthors.lighters,
        }
    }
}

/// The difficulties added so far.
struct Difficulties<'a> {
    loader: &'a Loader,
    folder: &'a Path,
    environments: &'a [Gc<Il2CppString>],
    color_schemes: Gc<Il2CppArray<Gc<ColorScheme>>>,
    beatmaps: Gc<Beatmaps>,
    basic_data: Gc<BasicData>,
}

impl Difficulties<'_> {
    /// Adds a difficulty, or logs why it has to be skipped. Fails if the whole
    /// level is unusable.
    fn add(&mut self, map: Difficulty) -> Result<()> {
        let skip = |reason: String| {
            log_warning(&format!(
                "Skipping a difficulty of {}: {reason}",
                self.folder.display()
            ));
            Ok(())
        };

        let characteristic_name = text(map.characteristic);
        let (mut characteristic, mut rotates) = (0, false);
        // SAFETY: the string and both outputs outlive the call.
        let known = unsafe {
            sc_characteristic(
                self.loader.characteristics,
                characteristic_name.as_ptr(),
                characteristic_name.len(),
                &mut characteristic,
                &mut rotates,
            )
        };
        if !known {
            return skip(format!("unknown characteristic '{characteristic_name}'"));
        }

        let mut difficulty = BeatmapDifficulty::Easy;
        let parsed = BeatmapDifficultySerializedMethods::BeatmapDifficultyFromSerializedName(
            map.name,
            ByRefMut::new(&mut difficulty),
        )?;
        if !parsed {
            return skip(format!("unknown difficulty '{}'", text(map.name)));
        }
        let difficulty = difficulty as i32;

        let Some(beatmap) = existing_file(self.folder, &map.beatmap) else {
            return skip(format!("no file '{}'", map.beatmap));
        };
        let lightshow = match existing_file(self.folder, &map.lightshow) {
            Some(path) => path,
            None if map.lightshow.is_empty() => PathBuf::new(),
            None => return skip(format!("no file '{}'", map.lightshow)),
        };

        let key = DifficultyKey {
            characteristic,
            difficulty,
        };
        if self.beatmaps.ContainsKey(key)? {
            return skip(format!(
                "duplicate {characteristic_name} '{}'",
                text(map.name)
            ));
        }

        let environment = map.environment.unwrap_or(rotates.into());
        let environment = usize::try_from(environment)
            .ok()
            .and_then(|index| self.environments.get(index))
            .ok_or_else(|| {
                format!(
                    "environment index {environment} is out of range for {} environments",
                    self.environments.len()
                )
            })?;
        let color_scheme = usize::try_from(map.color_scheme)
            .ok()
            .and_then(|index| elements(&self.color_schemes).get(index).copied())
            .unwrap_or(Gc::null());

        self.beatmaps.Add(
            key,
            FileDifficultyBeatmap::New(path_string(&beatmap), path_string(&lightshow))?,
        )?;
        self.basic_data.Add(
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
                concat(&[map.mappers]),
                concat(&[map.lighters]),
            )?,
        )?;
        Ok(())
    }

    fn level_data(
        &mut self,
        id: &str,
        song: &str,
        audio_data: Option<&str>,
    ) -> Result<Gc<FileSystemBeatmapLevelData>> {
        if self.basic_data._count == 0 {
            return Err("no usable difficulties".into());
        }
        let audio_data = audio_data.map(|name| self.folder.join(name));
        Ok(FileSystemBeatmapLevelData::New(
            new_string(id),
            path_string(&self.folder.join(song)),
            path_string(&audio_data.unwrap_or_default()),
            // The same C# class, spelled with the game's key.
            Gc::new(self.beatmaps.get_pointer_mut().cast()),
        )?)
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
        let mut info = environments.GetEnvironmentInfoBySerializedName(name)?;
        if info.is_null() {
            info = environments.GetFirstEnvironmentInfoWithType(default)?;
        }
        Ok(present(info, "default environment")?._serializedName)
    }

    fn difficulties<'a>(
        &'a self,
        folder: &'a Path,
        environments: &'a [Gc<Il2CppString>],
        color_schemes: Gc<Il2CppArray<Gc<ColorScheme>>>,
    ) -> Result<Difficulties<'a>> {
        Ok(Difficulties {
            loader: self,
            folder,
            environments,
            color_schemes,
            beatmaps: Beatmaps::New_0()?,
            basic_data: BasicData::New_0()?,
        })
    }

    fn preview(
        &self,
        folder: &Path,
        cover: Gc<Il2CppString>,
        song: Gc<Il2CppString>,
    ) -> Result<Gc<FileSystemPreviewMediaData>> {
        let folder = path_string(folder);
        Ok(FileSystemPreviewMediaData::New(
            self.sprites,
            self.clips,
            folder,
            cover,
            song,
        )?)
    }

    /// Loads the level in `folder`.
    pub fn load(&self, folder: &Path, wip: bool) -> Result<Gc<Il2CppObject>> {
        let info = read_info(folder)?;
        if level::is_v4(&info) {
            self.load_v4(folder, wip, parse_v4(&info)?)
        } else {
            self.load_v3(folder, wip, parse_v3(&info)?)
        }
    }

    /// Creates the level from a V2 or V3 save data.
    pub fn load_v3(
        &self,
        folder: &Path,
        wip: bool,
        save_data: Gc<StandardLevelInfoSaveData>,
    ) -> Result<Gc<Il2CppObject>> {
        let mut data = present(save_data, "save data")?;
        let names = Names::v3(&data);
        let files = names.files(folder);
        let id = level_id(&files, wip)?;
        let c_folder = c_path(folder)?;

        default_to(&mut data._environmentName, || new_string(""));
        default_to(&mut data._allDirectionsEnvironmentName, || new_string(""));
        default_to(&mut data._environmentNames, || new_array(0));
        default_to(&mut data._colorSchemes, || new_array(0));
        default_to(&mut data._difficultyBeatmapSets, || new_array(0));

        // These names belong to the game's environment assets, which stay loaded.
        let has_environments = !elements(&data._environmentNames).is_empty();
        let environments = if has_environments {
            elements(&data._environmentNames)
                .iter()
                .map(|name| self.environment(*name, EnvironmentType::Normal))
                .collect::<Result<Vec<_>>>()?
        } else {
            vec![
                self.environment(data._environmentName, EnvironmentType::Normal)?,
                self.environment(data._allDirectionsEnvironmentName, EnvironmentType::Circle)?,
            ]
        };
        let schemes = items(&data._colorSchemes)
            .map(|entry| entry.colorScheme)
            .filter(|scheme| !scheme.is_null())
            .collect();
        let schemes = color_schemes(schemes, |scheme| color_scheme_v3(&scheme))?;

        let duration = song_length(&files, || length_v3(folder, &data));

        let mut difficulties = self.difficulties(folder, &environments, schemes)?;
        for set in items(&data._difficultyBeatmapSets) {
            for map in items(&set._difficultyBeatmaps) {
                let characteristic = set._beatmapCharacteristicName;
                difficulties.add(Difficulty::v3(characteristic, &map, has_environments))?;
            }
        }
        let level_data = difficulties.level_data(&id, &names.song, None)?;

        let mut mappers = new_array(1);
        if let Some(mappers) = mappers.as_mut() {
            mappers.set(0, or_empty(data._levelAuthorName));
        }
        new_level(&LevelArgs {
            folder: c_folder.as_ptr(),
            save_data_v2: data,
            save_data_v4: Gc::null(),
            level_data,
            id: new_string(&id),
            song_name: or_empty(data._songName),
            song_sub_name: or_empty(data._songSubName),
            song_author: or_empty(data._songAuthorName),
            mappers,
            lighters: new_array(0),
            bpm: data._beatsPerMinute,
            loudness: -6.0,
            time_offset: data._songTimeOffset,
            preview_start: data._previewStartTime,
            preview_duration: data._previewDuration,
            duration,
            preview: self.preview(folder, data._coverImageFilename, data._songFilename)?,
            basic_data: Gc::new(difficulties.basic_data.get_pointer_mut().cast()),
        })
    }

    /// Creates the level from a V4 save data.
    pub fn load_v4(
        &self,
        folder: &Path,
        wip: bool,
        save_data: Gc<BeatmapLevelSaveData>,
    ) -> Result<Gc<Il2CppObject>> {
        let data = present(save_data, "save data")?;
        let names = Names::v4(&data);
        let files = names.files(folder);
        let id = level_id(&files, wip)?;
        let c_folder = c_path(folder)?;

        let duration = song_length(&files, || length_v4(folder, &data));

        if elements(&data.environmentNames).is_empty() {
            return Err("a V4 map must declare at least one environment name".into());
        }
        // These names belong to the game's environment assets, which stay loaded.
        let environments = elements(&data.environmentNames)
            .iter()
            .map(|name| self.environment(*name, EnvironmentType::Normal))
            .collect::<Result<Vec<_>>>()?;
        let overrides = level::has_legacy_color_overrides(&text(data.version));
        let schemes = color_schemes(items(&data.colorSchemes).collect(), |scheme| {
            color_scheme_v4(&scheme, overrides)
        })?;

        let mut difficulties = self.difficulties(folder, &environments, schemes)?;
        for map in items(&data.difficultyBeatmaps) {
            difficulties.add(Difficulty::v4(&map))?;
        }
        let level_data = difficulties.level_data(&id, &names.song, names.audio_data.as_deref())?;

        // The save data keeps these reachable.
        let maps = || items(&data.difficultyBeatmaps);
        let mappers: Vec<_> = maps().map(|map| map.beatmapAuthors.mappers).collect();
        let lighters: Vec<_> = maps().map(|map| map.beatmapAuthors.lighters).collect();

        let has_preview = !text(data.songPreviewFilename).is_empty();
        let preview_song = if has_preview {
            data.songPreviewFilename
        } else {
            data.audio.songFilename
        };
        new_level(&LevelArgs {
            folder: c_folder.as_ptr(),
            save_data_v2: Gc::null(),
            save_data_v4: data,
            level_data,
            id: new_string(&id),
            song_name: or_empty(data.song.title),
            song_sub_name: or_empty(data.song.subTitle),
            song_author: or_empty(data.song.author),
            mappers: concat(&mappers),
            lighters: concat(&lighters),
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
            basic_data: Gc::new(difficulties.basic_data.get_pointer_mut().cast()),
        })
    }
}

fn new_level(args: &LevelArgs) -> Result<Gc<Il2CppObject>> {
    // SAFETY: every reference in `args` is live and of the class C++ expects.
    present(unsafe { sc_new_level(args) }, "level")
}

/// Unwraps for C++, logging an error and returning null.
pub fn or_log<T>(folder: &Path, result: Result<Gc<T>>) -> *mut T {
    match result {
        Ok(mut object) => object.get_pointer_mut(),
        Err(error) => {
            log_warning(&format!("Cannot load {}: {error}", folder.display()));
            null_mut()
        }
    }
}
