//! `LevelLoader.cpp`: builds a `BeatmapLevel` from a level folder.
//!
//! The game's own deserializers read Info.dat, as on `main`. SongCore's extra
//! data comes from the same text through `song_load_rs::details`.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use bs_cordl::BeatmapLevelSaveDataVersion4::{AudioSaveData, BeatmapLevelSaveData};
use bs_cordl::BeatmapSaveDataVersion3::BeatmapSaveData as BeatmapSaveDataV3;
use bs_cordl::BeatmapSaveDataVersion4::{BeatmapSaveData as BeatmapSaveDataV4, LightshowSaveData};
use bs_cordl::GlobalNamespace::{
    AudioClipAsyncLoader, BeatmapBasicData, BeatmapLevel, BpmTimeProcessor, ColorScheme,
    EnvironmentInfoSO, EnvironmentName, EnvironmentType, EnvironmentsListModel,
    FileDifficultyBeatmap, FileSystemBeatmapLevelData, FileSystemPreviewMediaData,
    PlayerSensitivityFlag, SpriteAsyncLoader, StandardLevelInfoSaveData,
    StandardLevelInfoSaveData_DifficultyBeatmap,
};
use bs_cordl::Newtonsoft::Json::JsonConvert;
use bs_cordl::System::Collections::Generic::Dictionary_2;
use bs_cordl::UnityEngine::{Color, JsonUtility};
use quest_hook::libil2cpp::{ByRefMut, Gc, Il2CppArray, Il2CppString, SafePtr};
use serde_json::Value;
use song_load_rs::cache::CachedSongData;
use song_load_rs::details::{self, LevelDetails, SaveDataVersion};
use song_load_rs::hash::{self, DifficultyFiles};
use song_load_rs::version::{self, Version};
use song_load_rs::{audio, collect};
use songcore_il2cpp::{log_error, log_info, log_warn};

use crate::characteristics;
use crate::state::{cached_info, set_cached_info};
use crate::types::{BasicDataKey, Characteristic, CharacteristicDifficulty, Difficulty, GameplayType, reinterpret};
use crate::util::{copy, elements, is_empty, read, read_or_empty, store, string, strings};

/// The parsed Info.dat a level came from.
pub enum SaveData {
    V3(SafePtr<StandardLevelInfoSaveData>),
    V4(SafePtr<BeatmapLevelSaveData>),
}

/// `CustomBeatmapLevel`, kept on the Rust side. The `BeatmapLevel` itself is
/// a plain game object.
pub struct CustomLevel {
    pub path: PathBuf,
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
    pub fn difficulty_details(&self, key: &crate::types::BeatmapKey) -> Option<&details::DifficultyDetails> {
        let characteristic = characteristics::by_characteristic(key.characteristic)?;
        self.details
            .as_ref()?
            .difficulty(&characteristic.serialized_name, key.difficulty.0)
    }

    /// `BeatmapLevel.GetEnvironmentName` for `key`'s difficulty.
    pub fn environment_name(&self, key: &crate::types::BeatmapKey) -> String {
        let data: Option<Gc<BeatmapBasicData>> = crate::util::call_on(
            self.level(),
            "GetDifficultyBeatmapData",
            (key.gameplay_type, key.characteristic, key.difficulty),
        );
        data.and_then(|data| data.as_ref().map(|data| read_or_empty(data.environmentName._environmentName)))
            .unwrap_or_default()
    }
}

/// An exception or broken invariant that skips the level, as a C++ throw out
/// of `LoadCustomBeatmapLevel` did.
pub type Error = String;

fn exception<T>(result: quest_hook::libil2cpp::Result<T>) -> Result<T, Error> {
    result.map_err(|error| format!("{error:?}"))
}

/// `LevelLoader`'s dependencies.
pub struct LevelLoader {
    sprite_async_loader: SafePtr<SpriteAsyncLoader>,
    environments_list_model: SafePtr<EnvironmentsListModel>,
    clip_loader: SafePtr<AudioClipAsyncLoader>,
}

/// `Utils::ReadText`: empty for a missing or unreadable file.
fn read_text(path: &Path) -> String {
    if !path.is_file() {
        return String::new();
    }
    std::fs::read(path)
        .map(|bytes| String::from_utf8_lossy(&bytes).into_owned())
        .unwrap_or_default()
}

fn join(level: &Path, name: Gc<Il2CppString>) -> PathBuf {
    level.join(read_or_empty(name))
}

fn path_string(path: &Path) -> Gc<Il2CppString> {
    string(&path.to_string_lossy())
}

fn non_empty(text: Gc<Il2CppString>) -> Gc<Il2CppString> {
    if text.is_null() { string("") } else { text }
}

fn white() -> Color {
    Color { r: 1.0, g: 1.0, b: 1.0, a: 1.0 }
}

fn parse_difficulty(name: Gc<Il2CppString>) -> Option<Difficulty> {
    let mut difficulty = Difficulty(0);
    let parsed: bool = crate::util::call_static(
        "",
        "BeatmapDifficultySerializedMethods",
        "BeatmapDifficultyFromSerializedName",
        (name, ByRefMut::new(&mut difficulty)),
    )?;
    parsed.then_some(difficulty)
}

/// `HasLegacyColorOverrides`: up to four non-negative integer parts. With at
/// least two, versions before 4.0.1 had both overrides on.
fn has_legacy_color_overrides(version: Gc<Il2CppString>) -> bool {
    read(version).is_some_and(|text| legacy_color_overrides(&text))
}

fn legacy_color_overrides(text: &str) -> bool {
    let mut parts = [0i32; 4];
    let mut rest = text;
    for index in 0..parts.len() {
        let digits = rest
            .char_indices()
            .take_while(|&(i, c)| c.is_ascii_digit() || (i == 0 && (c == '-' || c == '+')))
            .count();
        let Ok(value) = rest[..digits].parse::<i32>() else {
            return false;
        };
        if rest.starts_with('+') || value < 0 {
            return false;
        }
        parts[index] = value;
        rest = &rest[digits..];
        if rest.is_empty() {
            let version = Version::new(parts[0], parts[1], parts[2]);
            return index > 0 && version < Version::new(4, 0, 1);
        }
        let Some(after) = rest.strip_prefix('.') else {
            return false;
        };
        rest = after;
    }
    false
}

/// `ConvertHTMLStringToColor`: a `#` is prepended when missing.
fn html_color(text: Gc<Il2CppString>) -> Color {
    let black = Color { r: 0.0, g: 0.0, b: 0.0, a: 1.0 };
    let Some(text) = read(text) else {
        return black;
    };
    let text = if text.starts_with('#') { text } else { format!("#{text}") };
    songcore_il2cpp::bsml::parse_html_color(&text)
        .map(|[r, g, b, a]| Color { r, g, b, a })
        .unwrap_or(black)
}

/// Defaults a missing alpha to 1 for V2 colour schemes, as PC SongCore does.
/// The game reads a missing alpha as 0, which leaves grouped lights unlit.
fn default_missing_alpha(save_data: &StandardLevelInfoSaveData, doc: &Value) {
    let Some(schemes) = doc.get("_colorSchemes").and_then(Value::as_array) else {
        return;
    };
    let saved = elements(save_data._colorSchemes);
    for (json, entry) in schemes.iter().zip(saved) {
        let Some(mut scheme) = entry.as_ref().map(|entry| entry.colorScheme) else {
            continue;
        };
        let Some(scheme) = scheme.as_mut() else {
            continue;
        };
        let Some(json) = json.get("colorScheme").filter(|json| json.is_object()) else {
            continue;
        };
        let fix = |name: &str, color: &mut Color| {
            if json
                .get(name)
                .and_then(Value::as_object)
                .is_some_and(|color| !color.contains_key("a"))
            {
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

type FileDict = Dictionary_2<CharacteristicDifficulty, Gc<FileDifficultyBeatmap>>;
type BasicDict = Dictionary_2<BasicDataKey, Gc<BeatmapBasicData>>;

/// What a level folder needs before a `BeatmapLevel` can be built.
struct Parsed<S> {
    save_data: Gc<S>,
    info: String,
    doc: Value,
}

impl LevelLoader {
    pub fn new(
        sprite_async_loader: Gc<SpriteAsyncLoader>,
        environments_list_model: Gc<EnvironmentsListModel>,
    ) -> Option<Self> {
        let clip_loader = AudioClipAsyncLoader::CreateDefault().ok()?;
        if sprite_async_loader.is_null() || environments_list_model.is_null() || clip_loader.is_null() {
            return None;
        }
        Some(Self {
            sprite_async_loader: SafePtr::new(sprite_async_loader),
            environments_list_model: SafePtr::new(environments_list_model),
            clip_loader: SafePtr::new(clip_loader),
        })
    }

    /// Loads one level. `Ok(None)` is a level that failed quietly, `Err` one
    /// that threw.
    pub fn load(&self, level: &Path, wip: bool) -> Result<Option<CustomLevel>, Error> {
        let info = collect::info_path(level).unwrap_or_else(|| level.join("Info.dat"));
        if version::from_file(&info) < Version::V4 {
            let Some(parsed) = self.save_data_v3(level) else {
                return Ok(None);
            };
            self.load_v3(level, wip, parsed)
        } else {
            let Some(parsed) = self.save_data_v4(level) else {
                return Ok(None);
            };
            self.load_v4(level, wip, parsed)
        }
    }

    /// `GetSaveDataFromV3` and `LoadCustomSaveData`.
    fn save_data_v3(&self, level: &Path) -> Option<Parsed<StandardLevelInfoSaveData>> {
        let Some(info_path) = collect::info_path(level) else {
            log_error(&format!(
                "no info.dat found for song @ '{}', returning null!",
                level.display()
            ));
            return None;
        };
        let info = read_text(&info_path);
        let save_data = match StandardLevelInfoSaveData::DeserializeFromJSONString(string(&info)) {
            Ok(save_data) => save_data,
            Err(error) => {
                log_error(&format!(
                    "GetSaveDataFromV3 can't Load File {}: {error:?}!",
                    level.display()
                ));
                return None;
            }
        };
        let Some(data) = save_data.as_ref() else {
            log_warn("Save Data is not valid!");
            log_error(&format!("Cannot load file from path: {}!", level.display()));
            return None;
        };
        if data._difficultyBeatmapSets.is_null() {
            log_warn("Save Data has no difficulty beatmaps!");
            log_error(&format!("Cannot load file from path: {}!", level.display()));
            return None;
        }
        let doc = match serde_json::from_str::<Value>(&info) {
            Ok(doc) => doc,
            Err(error) => {
                log_error(&format!(
                    "Error parsing json while loading custom level info v2: {error}"
                ));
                log_error(&format!("Cannot load file from path: {}!", level.display()));
                return None;
            }
        };
        default_missing_alpha(data, &doc);
        Some(Parsed { save_data, info, doc })
    }

    /// `GetSaveDataFromV4` and `LoadCustomSaveData`.
    fn save_data_v4(&self, level: &Path) -> Option<Parsed<BeatmapLevelSaveData>> {
        let Some(info_path) = collect::info_path(level) else {
            log_error(&format!(
                "no info.dat found for song @ '{}', returning null!",
                level.display()
            ));
            return None;
        };
        let info = read_text(&info_path);
        let save_data =
            match JsonConvert::DeserializeObject_Il2CppString3::<Gc<BeatmapLevelSaveData>>(string(&info)) {
                Ok(save_data) => save_data,
                Err(error) => {
                    log_error(&format!(
                        "GetSaveDataFromV4 can't Load File {}: {error:?}!",
                        level.display()
                    ));
                    return None;
                }
            };
        let Some(data) = save_data.as_ref() else {
            log_warn("Save Data is not valid!");
            log_error(&format!("Cannot load file from path: {}!", level.display()));
            return None;
        };
        if data.difficultyBeatmaps.is_null() {
            log_warn("Save Data has no difficulty beatmaps!");
            log_error(&format!("Cannot load file from path: {}!", level.display()));
            return None;
        }
        let doc = match serde_json::from_str::<Value>(&info) {
            Ok(doc) => doc,
            Err(error) => {
                log_error(&format!(
                    "Error parsing json while loading custom level info v4: {error}"
                ));
                log_error(&format!("Cannot load file from path: {}!", level.display()));
                return None;
            }
        };
        Some(Parsed { save_data, info, doc })
    }

    fn environment_info(&self, name: Gc<Il2CppString>, all_directions: bool) -> Gc<EnvironmentInfoSO> {
        let mut model = self.environments_list_model.as_weak();
        let Some(model) = model.as_mut() else {
            return Gc::null();
        };
        let found = model
            .GetEnvironmentInfoBySerializedName(name)
            .unwrap_or_default();
        if !found.is_null() {
            return found;
        }
        let kind = if all_directions { EnvironmentType::Circle } else { EnvironmentType::Normal };
        model.GetFirstEnvironmentInfoWithType(kind).unwrap_or_default()
    }

    fn environment_name(&self, name: Gc<Il2CppString>, all_directions: bool) -> EnvironmentName {
        let info = self.environment_info(name, all_directions);
        EnvironmentName {
            _environmentName: info.as_ref().map(|info| info._serializedName).unwrap_or_default(),
        }
    }

    fn preview(&self, level: &Path, cover: Gc<Il2CppString>, song: Gc<Il2CppString>) -> Result<Gc<FileSystemPreviewMediaData>, Error> {
        exception(FileSystemPreviewMediaData::New(
            self.sprite_async_loader.as_weak(),
            self.clip_loader.as_weak(),
            path_string(level),
            cover,
            song,
        ))
    }

    fn hash_v3(level: &Path, save_data: &StandardLevelInfoSaveData) -> Option<String> {
        let mut cached = cached_info(level)?;
        if let Some(sha1) = &cached.sha1 {
            return Some(sha1.clone());
        }
        let mut names = Vec::new();
        for set in elements(save_data._difficultyBeatmapSets) {
            let Some(set) = set.as_ref() else { continue };
            for beatmap in elements(set._difficultyBeatmaps) {
                if let Some(beatmap) = beatmap.as_ref() {
                    names.push(PathBuf::from(read_or_empty(beatmap._beatmapFilename)));
                }
            }
        }
        let sha1 = hash::hash_v2(level, names.iter().map(PathBuf::as_path), |path| {
            log_error(&format!("GetCustomLevelHash File {} did not exist", path.display()));
        })?;
        cached.sha1 = Some(sha1.clone());
        set_cached_info(level, cached);
        Some(sha1)
    }

    fn hash_v4(level: &Path, save_data: &BeatmapLevelSaveData) -> Option<String> {
        let mut cached = cached_info(level)?;
        if let Some(sha1) = &cached.sha1 {
            return Some(sha1.clone());
        }
        let files: Vec<(PathBuf, PathBuf)> = elements(save_data.difficultyBeatmaps)
            .into_iter()
            .filter_map(|beatmap| {
                let beatmap = beatmap.as_ref()?;
                Some((
                    PathBuf::from(read_or_empty(beatmap.beatmapDataFilename)),
                    PathBuf::from(read_or_empty(beatmap.lightshowDataFilename)),
                ))
            })
            .collect();
        let audio = PathBuf::from(read_or_empty(save_data.audio.audioDataFilename));
        let difficulties = files.iter().map(|(beatmap, lightshow)| DifficultyFiles {
            beatmap,
            lightshow,
        });
        let sha1 = hash::hash_v4(level, &audio, difficulties, |path| {
            log_error(&format!("GetCustomLevelHash File {} did not exist", path.display()));
        })?;
        cached.sha1 = Some(sha1.clone());
        set_cached_info(level, cached);
        Some(sha1)
    }

    /// `GetLengthForLevel`: the cache, then the audio file, then the map.
    fn length(level: &Path, song_file: &Path, from_map: impl FnOnce() -> f32) -> f32 {
        let cached = cached_info(level);
        if let Some(duration) = cached.as_ref().and_then(|cached| cached.song_duration) {
            return duration;
        }
        let save = |duration: f32| {
            let mut info = cached.clone().unwrap_or_else(CachedSongData::default);
            info.song_duration = Some(duration);
            set_cached_info(level, info);
            duration
        };
        let song = level.join(song_file);
        if song.is_file() {
            if let Ok(duration) = audio::ogg_vorbis_length(&song) {
                return save(duration);
            }
            let duration = audio::wav_riff_length(&song);
            if duration >= 0.0 && !duration.is_nan() {
                return save(duration);
            }
        }
        save(from_map())
    }

    fn length_from_map_v3(level: &Path, save_data: &StandardLevelInfoSaveData) -> f32 {
        let result = (|| -> Result<f32, Error> {
            let mut found = None;
            'sets: for set in elements(save_data._difficultyBeatmapSets) {
                let Some(set) = set.as_ref() else { continue };
                for beatmap in elements(set._difficultyBeatmaps).into_iter().rev() {
                    let name = beatmap.as_ref().map(|b| read_or_empty(b._beatmapFilename)).unwrap_or_default();
                    if !name.is_empty() && level.join(&name).is_file() {
                        found = Some(name);
                        break 'sets;
                    }
                }
            }
            let Some(name) = found else {
                log_warn(&format!(
                    "No diff files were found for level {} to get beatmap length",
                    level.display()
                ));
                return Ok(0.0);
            };
            let text = read_text(&level.join(name));
            let beatmap = exception(JsonUtility::FromJson_Il2CppString0::<Gc<BeatmapSaveDataV3>>(string(&text)))?;
            let Some(beatmap) = beatmap.as_ref() else {
                log_warn(&format!(
                    "Could not parse beatmap savedata for time from savedata string {text}"
                ));
                return Ok(0.0);
            };
            let mut highest = 0.0f32;
            if let Some(notes) = beatmap.colorNotes.as_ref() {
                for note in list_items(notes._items, notes._size) {
                    if let Some(note) = note.as_ref() && note.b > highest {
                        highest = note.b;
                    }
                }
            }
            if let Some(events) = beatmap.basicBeatmapEvents.as_ref() {
                for event in list_items(events._items, events._size) {
                    if let Some(event) = event.as_ref() && event.b > highest {
                        highest = event.b;
                    }
                }
            }
            let mut processor = exception(BpmTimeProcessor::New_f32_IReadOnlyList_1_1(
                save_data._beatsPerMinute,
                reinterpret(beatmap.bpmEvents),
            ))?;
            exception(processor.ConvertBeatToTime(highest))
        })();
        Self::map_length_result(result)
    }

    fn length_from_map_v4(level: &Path, save_data: &BeatmapLevelSaveData) -> f32 {
        let result = (|| -> Result<f32, Error> {
            let found = elements(save_data.difficultyBeatmaps).into_iter().find(|beatmap| {
                let name = beatmap.as_ref().map(|b| read_or_empty(b.beatmapDataFilename)).unwrap_or_default();
                !name.is_empty() && level.join(name).is_file()
            });
            let Some(found) = found.and_then(|beatmap| beatmap.as_ref().map(|b| (b.beatmapDataFilename, b.lightshowDataFilename))) else {
                log_warn(&format!(
                    "No diff files were found for level {} to get beatmap length",
                    level.display()
                ));
                return Ok(0.0);
            };
            let text = read_text(&join(level, found.0));
            let beatmap = exception(JsonUtility::FromJson_Il2CppString0::<Gc<BeatmapSaveDataV4>>(string(&text)))?;
            let Some(beatmap) = beatmap.as_ref() else {
                log_warn(&format!(
                    "Could not parse beatmap savedata for time from savedata string {text}"
                ));
                return Ok(0.0);
            };
            let mut highest = 0.0f32;
            for note in elements(beatmap.colorNotes) {
                if let Some(note) = note.as_ref() {
                    highest = note.b.max(highest);
                }
            }
            if !is_empty(found.1) {
                let text = read_text(&join(level, found.1));
                let lightshow = exception(JsonUtility::FromJson_Il2CppString0::<Gc<LightshowSaveData>>(string(&text)))?;
                if let Some(lightshow) = lightshow.as_ref() {
                    for event in elements(lightshow.basicEvents) {
                        if let Some(event) = event.as_ref() {
                            highest = event.b.max(highest);
                        }
                    }
                }
            }
            let text = read_text(&join(level, save_data.audio.audioDataFilename));
            let audio = exception(JsonUtility::FromJson_Il2CppString0::<Gc<AudioSaveData>>(string(&text)))?;
            let mut processor = exception(BpmTimeProcessor::New_AudioSaveData2(audio))?;
            exception(processor.ConvertBeatToTime(highest))
        })();
        Self::map_length_result(result)
    }

    fn map_length_result(result: Result<f32, Error>) -> f32 {
        match result {
            Ok(length) => length,
            Err(error) => {
                log_error(&format!("While determining length from map, caught exception {error}"));
                log_warn("Getting length from map failed, so duration will be 0");
                0.0
            }
        }
    }

    fn verify_v3(level: &Path, save_data: &StandardLevelInfoSaveData) -> bool {
        if !join(level, save_data._songFilename).is_file()
            || !join(level, save_data._coverImageFilename).is_file()
        {
            return false;
        }
        elements(save_data._difficultyBeatmapSets).into_iter().all(|set| {
            set.as_ref().is_none_or(|set| {
                elements(set._difficultyBeatmaps)
                    .into_iter()
                    .all(|beatmap| beatmap.as_ref().is_none_or(|b| join(level, b._beatmapFilename).is_file()))
            })
        })
    }

    fn verify_v4(level: &Path, save_data: &BeatmapLevelSaveData) -> bool {
        if !join(level, save_data.audio.songFilename).is_file()
            || !join(level, save_data.coverImageFilename).is_file()
            || !join(level, save_data.audio.audioDataFilename).is_file()
        {
            return false;
        }
        elements(save_data.difficultyBeatmaps).into_iter().all(|beatmap| {
            let Some(beatmap) = beatmap.as_ref() else {
                return true;
            };
            if beatmap.beatmapDataFilename.is_null() || !join(level, beatmap.beatmapDataFilename).is_file() {
                return false;
            }
            let light = read_or_empty(beatmap.lightshowDataFilename);
            light.is_empty() || level.join(light).is_file()
        })
    }

    fn level_id(hash: &str, wip: bool) -> String {
        format!("{}{hash}{}", crate::CUSTOM_LEVEL_PREFIX, if wip { " WIP" } else { "" })
    }

    /// `LoadCustomBeatmapLevel` for V2 and V3 Info.dat.
    fn load_v3(&self, level: &Path, wip: bool, parsed: Parsed<StandardLevelInfoSaveData>) -> Result<Option<CustomLevel>, Error> {
        let mut save_data_gc = parsed.save_data;
        let save_data = save_data_gc.as_mut().ok_or("null save data")?;
        if !Self::verify_v3(level, save_data) {
            log_warn(&format!("Map {} was missing files!", level.display()));
            return Ok(None);
        }
        let hash = Self::hash_v3(level, save_data).ok_or("Level has no hash")?;
        let level_id = Self::level_id(&hash, wip);

        let song_name = non_empty(save_data._songName);
        let song_sub_name = non_empty(save_data._songSubName);
        let song_author_name = non_empty(save_data._songAuthorName);
        let level_author_name = non_empty(save_data._levelAuthorName);

        if save_data._environmentName.is_null() {
            store(&mut save_data._environmentName, string(""));
        }
        let environment = self.environment_name(save_data._environmentName, false);
        if save_data._allDirectionsEnvironmentName.is_null() {
            store(&mut save_data._allDirectionsEnvironmentName, string(""));
        }
        let all_directions = self.environment_name(save_data._allDirectionsEnvironmentName, true);
        if save_data._environmentNames.is_null() {
            store(&mut save_data._environmentNames, strings(&[]));
        }
        let environment_infos: Vec<EnvironmentName> = elements(save_data._environmentNames)
            .into_iter()
            .map(|name| self.environment_name(name, false))
            .collect();
        if save_data._colorSchemes.is_null() {
            store(&mut save_data._colorSchemes, Il2CppArray::new(std::iter::empty()));
        }
        let color_schemes = Self::color_schemes_v3(save_data)?;
        if save_data._difficultyBeatmapSets.is_null() {
            store(&mut save_data._difficultyBeatmapSets, Il2CppArray::new(std::iter::empty()));
        }

        let song_file = PathBuf::from(read_or_empty(save_data._songFilename));
        let duration = Self::length(level, &song_file, || Self::length_from_map_v3(level, save_data));

        let environment_names = if environment_infos.is_empty() {
            vec![environment, all_directions]
        } else {
            environment_infos
        };

        let preview = self.preview(level, save_data._coverImageFilename, save_data._songFilename)?;
        let (level_data, basic_data, count) =
            self.level_data_v3(level, &level_id, &environment_names, &color_schemes, save_data)?;
        if count == 0 {
            return Ok(None);
        }

        let beatmap_level = exception(BeatmapLevel::New(
            -1,
            false,
            string(&level_id),
            song_name,
            song_sub_name,
            song_author_name,
            strings(&[level_author_name]),
            strings(&[]),
            save_data._beatsPerMinute,
            -6.0,
            save_data._songTimeOffset,
            save_data._previewStartTime,
            save_data._previewDuration,
            duration,
            PlayerSensitivityFlag::Safe,
            reinterpret(preview),
            reinterpret(basic_data),
        ))?;

        let details = details::parse(&parsed.doc, SaveDataVersion::V3);
        Ok(Some(CustomLevel {
            path: level.to_path_buf(),
            wip,
            hash,
            level_id,
            level: SafePtr::new(beatmap_level),
            level_data: SafePtr::new(level_data),
            save_data: SaveData::V3(SafePtr::new(save_data_gc)),
            info: parsed.info.into(),
            details,
        }))
    }

    /// `GetColorSchemes`: entries without a scheme are skipped, so later
    /// indices shift.
    fn color_schemes_v3(save_data: &StandardLevelInfoSaveData) -> Result<Vec<Gc<ColorScheme>>, Error> {
        let mut schemes = Vec::new();
        for entry in elements(save_data._colorSchemes) {
            let Some(scheme) = entry.as_ref().and_then(|entry| entry.colorScheme.as_ref()) else {
                continue;
            };
            schemes.push(exception(ColorScheme::New_Il2CppString_Il2CppString__cordl_bool_Il2CppString__cordl_bool__cordl_bool_Color_Color__cordl_bool_Color_Color_Color__cordl_bool_Color_Color_Color_Color1(
                scheme.colorSchemeId,
                string(""),
                false,
                string(""),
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
            ))?);
        }
        Ok(schemes)
    }

    fn basic_data(
        njs: f32,
        offset: f32,
        environment: &EnvironmentName,
        scheme: Gc<ColorScheme>,
        mappers: Gc<Il2CppArray<Gc<Il2CppString>>>,
        lighters: Gc<Il2CppArray<Gc<Il2CppString>>>,
    ) -> Result<Gc<BeatmapBasicData>, Error> {
        exception(BeatmapBasicData::New(
            njs,
            offset,
            EnvironmentName { _environmentName: environment._environmentName },
            scheme,
            0,
            0,
            0,
            0,
            mappers,
            lighters,
        ))
    }

    /// `GetBeatmapLevelAndBasicData` for V2 and V3.
    fn level_data_v3(
        &self,
        level: &Path,
        level_id: &str,
        environment_names: &[EnvironmentName],
        color_schemes: &[Gc<ColorScheme>],
        save_data: &StandardLevelInfoSaveData,
    ) -> Result<(Gc<FileSystemBeatmapLevelData>, Gc<BasicDict>, usize), Error> {
        let mut files = exception(FileDict::New_0())?;
        let mut basic = exception(BasicDict::New_0())?;
        let files_mut = files.as_mut().ok_or("null dictionary")?;
        let basic_mut = basic.as_mut().ok_or("null dictionary")?;
        let had_environment_names = !elements(save_data._environmentNames).is_empty();
        let mut keys = HashSet::new();

        for set in elements(save_data._difficultyBeatmapSets) {
            let Some(set) = set.as_ref() else { continue };
            let name = read_or_empty(set._beatmapCharacteristicName);
            let Some(characteristic) = characteristics::by_serialized_name(&name) else {
                log_warn(&format!(
                    "Got null characteristic for characteristic name {name}, skipping..."
                ));
                continue;
            };
            for beatmap in elements(set._difficultyBeatmaps) {
                let Some(beatmap) = beatmap.as_ref() else { continue };
                let beatmap: &StandardLevelInfoSaveData_DifficultyBeatmap = beatmap;
                let Some(difficulty) = parse_difficulty(beatmap._difficulty) else {
                    log_warn(&format!(
                        "Failed to parse a diff string: {}, skipping...",
                        read_or_empty(beatmap._difficulty)
                    ));
                    continue;
                };
                let path = join(level, beatmap._beatmapFilename);
                if !path.is_file() {
                    log_warn(&format!("Diff file '{}' does not exist, skipping...", path.display()));
                    continue;
                }
                let key = CharacteristicDifficulty {
                    characteristic: Characteristic(characteristic.sorting_order),
                    difficulty,
                };
                if !keys.insert(key) {
                    log_warn(&format!(
                        "Duplicate characteristic/difficulty: {}/{}",
                        characteristic.serialized_name, difficulty.0
                    ));
                    continue;
                }
                exception(files_mut.Add(key, exception(FileDifficultyBeatmap::New(path_string(&path), string("")))?))?;

                let index = if had_environment_names {
                    beatmap._environmentNameIdx
                } else if characteristic.contains_rotation_events {
                    1
                } else {
                    0
                };
                let environment = usize::try_from(index)
                    .ok()
                    .and_then(|index| environment_names.get(index))
                    .ok_or_else(|| {
                        format!(
                            "Environment index {index} is out of range for {} environments",
                            environment_names.len()
                        )
                    })?;
                let scheme = usize::try_from(beatmap._beatmapColorSchemeIdx)
                    .ok()
                    .and_then(|index| color_schemes.get(index).copied())
                    .unwrap_or_default();
                let data = Self::basic_data(
                    beatmap._noteJumpMovementSpeed,
                    beatmap._noteJumpStartBeatOffset,
                    environment,
                    scheme,
                    strings(&[]),
                    strings(&[]),
                )?;
                exception(basic_mut.Add(
                    BasicDataKey {
                        gameplay_type: GameplayType::BEAT_SABER,
                        characteristic: key.characteristic,
                        difficulty,
                    },
                    data,
                ))?;
            }
        }

        let data = exception(FileSystemBeatmapLevelData::New(
            string(level_id),
            path_string(&join(level, save_data._songFilename)),
            string(""),
            reinterpret(files),
        ))?;
        Ok((data, basic, keys.len()))
    }

    /// `LoadCustomBeatmapLevel` for V4 Info.dat.
    fn load_v4(&self, level: &Path, wip: bool, parsed: Parsed<BeatmapLevelSaveData>) -> Result<Option<CustomLevel>, Error> {
        let save_data_gc = parsed.save_data;
        let save_data = save_data_gc.as_ref().ok_or("null save data")?;
        if !Self::verify_v4(level, save_data) {
            log_warn(&format!("Map {} was missing files!", level.display()));
            return Ok(None);
        }
        let hash = Self::hash_v4(level, save_data).ok_or("Level has no hash")?;
        let level_id = Self::level_id(&hash, wip);

        let song_name = non_empty(save_data.song.title);
        let song_sub_name = non_empty(save_data.song.subTitle);
        let song_author_name = non_empty(save_data.song.author);
        let audio = &save_data.audio;
        let lufs = if audio.lufs != 0.0 { audio.lufs } else { -6.0 };

        let song_file = PathBuf::from(read_or_empty(audio.songFilename));
        let duration = Self::length(level, &song_file, || Self::length_from_map_v4(level, save_data));

        let preview_file = if is_empty(save_data.songPreviewFilename) {
            audio.songFilename
        } else {
            save_data.songPreviewFilename
        };
        let preview = self.preview(level, save_data.coverImageFilename, preview_file)?;
        let (level_data, basic_data, count) = self.level_data_v4(level, &level_id, save_data)?;
        if count == 0 {
            return Ok(None);
        }

        let mut mappers = Vec::new();
        let mut lighters = Vec::new();
        for beatmap in elements(save_data.difficultyBeatmaps) {
            let Some(beatmap) = beatmap.as_ref() else { continue };
            mappers.extend(elements(beatmap.beatmapAuthors.mappers));
            lighters.extend(elements(beatmap.beatmapAuthors.lighters));
        }

        let beatmap_level = exception(BeatmapLevel::New(
            -1,
            false,
            string(&level_id),
            song_name,
            song_sub_name,
            song_author_name,
            strings(&mappers),
            strings(&lighters),
            audio.bpm,
            lufs,
            0.0,
            audio.previewStartTime,
            audio.previewDuration,
            duration,
            PlayerSensitivityFlag::Safe,
            reinterpret(preview),
            reinterpret(basic_data),
        ))?;

        let details = details::parse(&parsed.doc, SaveDataVersion::V4);
        Ok(Some(CustomLevel {
            path: level.to_path_buf(),
            wip,
            hash,
            level_id,
            level: SafePtr::new(beatmap_level),
            level_data: SafePtr::new(level_data),
            save_data: SaveData::V4(SafePtr::new(save_data_gc)),
            info: parsed.info.into(),
            details,
        }))
    }

    /// `CustomLevelLoader.CreateBeatmapLevelDataFromV4`.
    fn level_data_v4(
        &self,
        level: &Path,
        level_id: &str,
        save_data: &BeatmapLevelSaveData,
    ) -> Result<(Gc<FileSystemBeatmapLevelData>, Gc<BasicDict>, usize), Error> {
        let names = elements(save_data.environmentNames);
        if names.is_empty() {
            return Err("V4 map must declare at least one environment name".into());
        }
        let mut files = exception(FileDict::New_0())?;
        let mut basic = exception(BasicDict::New_0())?;
        let files_mut = files.as_mut().ok_or("null dictionary")?;
        let basic_mut = basic.as_mut().ok_or("null dictionary")?;

        log_info(&format!(
            "Environments {}",
            names.iter().map(|name| read_or_empty(*name)).collect::<Vec<_>>().join(";")
        ));
        let environment_names: Vec<EnvironmentName> = names
            .iter()
            .map(|&name| {
                let environment = self.environment_name(name, false);
                log_info(&format!("Environment {}", read_or_empty(environment._environmentName)));
                environment
            })
            .collect();

        let mut color_schemes = Vec::new();
        let saved_schemes = elements(save_data.colorSchemes);
        if !saved_schemes.is_empty() {
            let legacy = has_legacy_color_overrides(save_data.version);
            for scheme in saved_schemes {
                let Some(scheme) = scheme.as_ref() else {
                    return Err("null colour scheme".into());
                };
                let name = scheme.colorSchemeName;
                let created = exception(ColorScheme::New_Il2CppString_Il2CppString__cordl_bool_Il2CppString__cordl_bool__cordl_bool_Color_Color__cordl_bool_Color_Color_Color__cordl_bool_Color_Color_Color_Color1(
                    name,
                    name,
                    true,
                    name,
                    false,
                    legacy || scheme.overrideNotes,
                    html_color(scheme.saberAColor),
                    html_color(scheme.saberBColor),
                    legacy || scheme.overrideLights,
                    html_color(scheme.environmentColor0),
                    html_color(scheme.environmentColor1),
                    white(),
                    true,
                    html_color(scheme.environmentColor0Boost),
                    html_color(scheme.environmentColor1Boost),
                    white(),
                    html_color(scheme.obstaclesColor),
                ))?;
                log_info(&format!("ColorScheme ptr: {:p}", created.get_pointer()));
                color_schemes.push(created);
            }
        }

        let mut keys = HashSet::new();
        for beatmap in elements(save_data.difficultyBeatmaps) {
            let Some(beatmap) = beatmap.as_ref() else { continue };
            let name = read_or_empty(beatmap.characteristic);
            let Some(characteristic) = characteristics::by_serialized_name(&name) else {
                log_warn(&format!(
                    "Got null characteristic for characteristic name {name}, skipping..."
                ));
                continue;
            };
            let Some(difficulty) = parse_difficulty(beatmap.difficulty) else {
                log_warn(&format!(
                    "Failed to parse a diff string: {}, skipping...",
                    read_or_empty(beatmap.difficulty)
                ));
                continue;
            };
            let path = join(level, beatmap.beatmapDataFilename);
            if !path.is_file() {
                log_warn(&format!("Diff file '{}' does not exist, skipping...", path.display()));
                continue;
            }
            let lighting = if is_empty(beatmap.lightshowDataFilename) {
                PathBuf::new()
            } else {
                join(level, beatmap.lightshowDataFilename)
            };
            if !lighting.as_os_str().is_empty() && !lighting.is_file() {
                log_warn(&format!(
                    "Diff Lighting file '{}' does not exist, skipping...",
                    lighting.display()
                ));
                continue;
            }
            let key = CharacteristicDifficulty {
                characteristic: Characteristic(characteristic.sorting_order),
                difficulty,
            };
            if !keys.insert(key) {
                log_warn(&format!(
                    "Duplicate characteristic/difficulty: {}/{}",
                    characteristic.serialized_name, difficulty.0
                ));
                continue;
            }
            exception(files_mut.Add(
                key,
                exception(FileDifficultyBeatmap::New(path_string(&path), path_string(&lighting)))?,
            ))?;

            let index = beatmap.environmentNameIdx;
            let environment = usize::try_from(index)
                .ok()
                .and_then(|index| environment_names.get(index))
                .ok_or_else(|| {
                    format!(
                        "Environment index {index} is out of range for {} environments",
                        environment_names.len()
                    )
                })?;
            let scheme = usize::try_from(beatmap.beatmapColorSchemeIdx)
                .ok()
                .and_then(|index| color_schemes.get(index).copied())
                .unwrap_or_default();
            log_info(&format!(
                "Creating basic data with env name {} and color scheme {}",
                read_or_empty(environment._environmentName),
                scheme
                    .as_ref()
                    .map(|scheme| read_or_empty(scheme._colorSchemeId))
                    .unwrap_or_else(|| "null".into())
            ));
            let data = Self::basic_data(
                beatmap.noteJumpMovementSpeed,
                beatmap.noteJumpStartBeatOffset,
                environment,
                scheme,
                strings(&elements(beatmap.beatmapAuthors.mappers)),
                strings(&elements(beatmap.beatmapAuthors.lighters)),
            )?;
            exception(basic_mut.Add(
                BasicDataKey {
                    gameplay_type: GameplayType::BEAT_SABER,
                    characteristic: key.characteristic,
                    difficulty,
                },
                data,
            ))?;
        }

        let data = exception(FileSystemBeatmapLevelData::New(
            string(level_id),
            path_string(&join(level, save_data.audio.songFilename)),
            path_string(&join(level, save_data.audio.audioDataFilename)),
            reinterpret(files),
        ))?;
        Ok((data, basic, keys.len()))
    }
}

/// The live items of a `List<T>`.
fn list_items<T: Copy + for<'a> quest_hook::libil2cpp::Type<Held<'a> = T>>(
    items: Gc<Il2CppArray<T>>,
    size: i32,
) -> Vec<T> {
    let mut items = elements(items);
    items.truncate(size.max(0) as usize);
    items
}

#[cfg(test)]
mod tests {
    use super::legacy_color_overrides;

    #[test]
    fn legacy_overrides() {
        assert!(legacy_color_overrides("4.0.0"));
        assert!(legacy_color_overrides("4.0"));
        assert!(!legacy_color_overrides("4.0.1"));
        assert!(!legacy_color_overrides("4"));
        assert!(!legacy_color_overrides("4.-1"));
        assert!(!legacy_color_overrides("4.0.0.0.0"));
        assert!(!legacy_color_overrides("v4.0.0"));
        assert!(legacy_color_overrides("3.9.9.9"));
    }
}
