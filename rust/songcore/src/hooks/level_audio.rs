//! Balances the reference count of a custom level's gameplay audio, and fully
//! unloads a custom level's data when the game's level cache drops it.

use std::cell::Cell;
use std::collections::HashMap;
use std::ffi::c_void;
use std::sync::Mutex;
use std::sync::atomic::{AtomicPtr, Ordering};

use bs_cordl::GlobalNamespace::{
    AudioClipAsyncLoader, BeatmapLevelLoader, BeatmapLevelsModel, FileSystemBeatmapLevelData,
    GameplayCoreSceneSetupData, IBeatmapLevelData, ReferenceCountingCache_2,
};
use bs_cordl::System::Threading::Tasks::Task_1;
use bs_cordl::UnityEngine::AudioClip;
use log::error;
use quest_hook::hook;
use quest_hook::libil2cpp::{ByRefMut, Gc, Il2CppClass, Il2CppObject, Il2CppString};
use songcore_core::CUSTOM_LEVEL_PREFIX;
use songcore_core::util::{self, Any};

use crate::hooks::{custom_id, raw_hook};

pub fn install() {
    install!(load_song, handle_item_will_be_removed_from_cache,);
    install_gameplay_load_move_next();
}

type SongAudioTask = Task_1<Gc<AudioClip>>;

// The level LRU erases entries. The LRU and the cache own the managed
// objects; this records identity only and never keeps them alive. A
// loader-cache hit may belong only to a menu request, so this level's own
// acquisition is tracked to reuse its reference on revisits and release it
// once on eviction.
static LEVEL_AUDIO_REQUESTS: Mutex<Option<HashMap<usize, usize>>> = Mutex::new(None);

fn audio_requests<R>(f: impl FnOnce(&mut HashMap<usize, usize>) -> R) -> R {
    let mut requests = LEVEL_AUDIO_REQUESTS
        .lock()
        .expect("the audio requests lock is never poisoned");
    f(requests.get_or_insert_with(HashMap::new))
}

thread_local! {
    static GAMEPLAY_AUDIO_CONTEXT: Cell<*mut GameplayCoreSceneSetupData> = const { Cell::new(std::ptr::null_mut()) };
}

static GAMEPLAY_LOAD_MOVE_NEXT: AtomicPtr<c_void> = AtomicPtr::new(std::ptr::null_mut());

type MoveNext = extern "C" fn(*mut Il2CppObject, *const c_void);

/// Lets `LoadSong` find the gameplay setup during this async resume, and
/// restores the previous context when `MoveNext` returns.
extern "C" fn gameplay_load_move_next(this: *mut Il2CppObject, method: *const c_void) {
    let owner = songcore_il2cpp::get_object(songcore_il2cpp::Object(this.cast()), c"<>4__this");
    let previous = GAMEPLAY_AUDIO_CONTEXT.replace(owner.0.cast());
    let original = GAMEPLAY_LOAD_MOVE_NEXT.load(Ordering::Acquire);
    if !original.is_null() {
        // SAFETY: the trampoline has `MoveNext`'s signature.
        let original = unsafe { std::mem::transmute::<*mut c_void, MoveNext>(original) };
        original(this, method);
    }
    GAMEPLAY_AUDIO_CONTEXT.set(previous);
}

fn install_gameplay_load_move_next() {
    let method = Il2CppClass::find("", "GameplayCoreSceneSetupData").and_then(|class| {
        class
            .nested_types()
            .iter()
            .find(|nested| nested.name().starts_with("<LoadAndTransformBeatmapDataAsync>d__"))?
            .methods()
            .iter()
            .find(|method| method.name() == "MoveNext" && method.parameters().is_empty())
            .copied()
    });
    let replacement = gameplay_load_move_next as MoveNext as *mut c_void;
    if let Some(original) = raw_hook("gameplay_load_move_next", method, replacement) {
        GAMEPLAY_LOAD_MOVE_NEXT.store(original, Ordering::Release);
    }
}

fn class_is(object: Gc<Any>, namespace: &std::ffi::CStr, name: &std::ffi::CStr) -> bool {
    let class = songcore_il2cpp::class(namespace, name);
    unsafe { songcore_il2cpp::ffi::sc_is_instance(songcore_il2cpp::Object(object.get_pointer().cast_mut().cast()), class) }
}

/// The level data the gameplay setup's level loader cached for `level_id`.
fn cached_level_data(levels_model: Gc<BeatmapLevelsModel>, level_id: Gc<Il2CppString>) -> Option<Gc<IBeatmapLevelData>> {
    let mut model = levels_model;
    let level_loader: Gc<Any> = util::cast(model.as_mut()?.levelLoader);
    if !class_is(level_loader, c"", c"BeatmapLevelLoader") {
        return None;
    }
    let mut level_loader = util::cast::<_, BeatmapLevelLoader>(level_loader);
    let mut cache = level_loader.as_mut()?._loadedBeatmapLevelDataCache;
    let cache = cache.as_mut()?;
    let mut data = Gc::<IBeatmapLevelData>::null();
    cache.TryGetFromCache(level_id, ByRefMut::new(&mut data)).ok()?.then_some(data)
}

#[hook("", "AudioClipAsyncLoaderExtensions", "LoadSong")]
fn load_song(loader: Gc<AudioClipAsyncLoader>, data: Gc<IBeatmapLevelData>) -> Gc<SongAudioTask> {
    let context = GAMEPLAY_AUDIO_CONTEXT.get();
    let Some(setup) = (unsafe { context.as_mut() }) else {
        return load_song.original(loader, data);
    };
    let level_id = setup.beatmapLevel.as_ref().map(|level| level.levelID).unwrap_or_default();
    let setup_data: Gc<IBeatmapLevelData> = util::cast(setup._beatmapLevelData_k__BackingField);
    // Does the level cache hold this gameplay data? Then the cached task may
    // be returned instead of loading again.
    let cached_gameplay = loader.get_pointer() == setup._audioClipAsyncLoader.get_pointer()
        && data.get_pointer() == setup_data.get_pointer()
        && custom_id(level_id, CUSTOM_LEVEL_PREFIX)
        && cached_level_data(setup._beatmapLevelsModel, level_id)
            .is_some_and(|cached| cached.get_pointer() == data.get_pointer());
    if !cached_gameplay {
        return load_song.original(loader, data);
    }
    // The state machine acquires the song once per resume. Nested or menu
    // work after that keeps the original reference counting.
    GAMEPLAY_AUDIO_CONTEXT.set(std::ptr::null_mut());

    if !class_is(util::cast(data), c"", c"FileSystemBeatmapLevelData") {
        return load_song.original(loader, data);
    }
    let mut file_data = util::cast::<_, FileSystemBeatmapLevelData>(data);
    let mut loader_object = loader;
    let (Some(file_data), Some(loader_ref)) = (file_data.as_mut(), loader_object.as_mut()) else {
        return load_song.original(loader, data);
    };
    let Ok(key) = loader_ref.GetCacheKey_Il2CppString1(file_data._audioClipPath) else {
        return load_song.original(loader, data);
    };
    let mut cache = util::cast::<_, ReferenceCountingCache_2<i32, Gc<SongAudioTask>>>(loader_ref._cache);

    let data_key = data.get_pointer() as usize;
    let owned = audio_requests(|requests| requests.get(&data_key).copied());
    if let (Some(owned), Some(cache)) = (owned, cache.as_mut()) {
        let mut task = Gc::<SongAudioTask>::null();
        let found = cache.TryGet(key, ByRefMut::new(&mut task)).unwrap_or(false);
        if found && task.get_pointer() as usize == owned && cache.GetReferenceCount(key).unwrap_or(0) > 0 {
            return task;
        }
    }
    let task = load_song.original(loader, data);
    if !task.is_null() {
        audio_requests(|requests| requests.insert(data_key, task.get_pointer() as usize));
    }
    task
}

// Makes sure a custom level's data is fully unloaded.
#[hook("", "BeatmapLevelLoader", "HandleItemWillBeRemovedFromCache")]
fn handle_item_will_be_removed_from_cache(
    this: &mut BeatmapLevelLoader,
    beatmap_level_id: Gc<Il2CppString>,
    beatmap_level: Gc<IBeatmapLevelData>,
) {
    audio_requests(|requests| requests.remove(&(beatmap_level.get_pointer() as usize)));
    handle_item_will_be_removed_from_cache.original(this, beatmap_level_id, beatmap_level);
    if custom_id(beatmap_level_id, CUSTOM_LEVEL_PREFIX)
        && let Some(loader) = this._beatmapLevelDataLoader.as_mut()
        && let Err(error) = loader.TryUnload(beatmap_level_id)
    {
        error!("TryUnload threw: {error:?}");
    }
}
