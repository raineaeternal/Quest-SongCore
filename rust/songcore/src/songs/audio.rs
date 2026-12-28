//! Which song each played level has already loaded.
//!
//! The game's `AudioClipAsyncLoader` counts the requests for a song. The menu's preview and the
//! played level each make their own, so a song that is in its cache may only be there for the menu.
//! This remembers the request of each level, so that playing the level again uses that one instead of
//! adding to the count, and evicting the level releases the song.

use std::collections::HashMap;
use std::sync::{Mutex, MutexGuard};
use std::thread::{self, ThreadId};

use anyhow::{Context, Result};
use bs_cordl::GlobalNamespace::{
    AudioClipAsyncLoader, BeatmapLevelLoader, FileSystemBeatmapLevelData,
    GameplayCoreSceneSetupData, IBeatmapLevelData, ReferenceCountingCache_2,
};
use bs_cordl::System::Threading::Tasks::Task_1;
use bs_cordl::UnityEngine::AudioClip;
use quest_hook::libil2cpp::{Gc, NonNullGc, SafePtr};

use crate::beatmap::GameLevel;
use crate::utils::ExceptionText;

/// The game's task for loading a song.
pub type SongTask = Task_1<Gc<AudioClip>>;

/// The hooks in `hooks/song_loading.rs` call this.
#[derive(Default)]
pub struct SongAudio {
    /// What each thread is loading to play, while it is in that method.
    setups: Mutex<HashMap<ThreadId, SafePtr<GameplayCoreSceneSetupData>>>,
    /// The address of the task that each level data requested, by the address of the data. Only to
    /// compare. The game's caches own both, and [`Self::evicted`] removes an entry with its data.
    tasks: Mutex<HashMap<usize, usize>>,
}

impl SongAudio {
    /// `setup` is loading its level on this thread, until the result is dropped.
    pub fn loading(&self, setup: Gc<GameplayCoreSceneSetupData>) -> Loading<'_> {
        Loading { audio: self, previous: self.set_setup(setup.as_nonnull().map(SafePtr::new)) }
    }

    /// The request for the song of the custom level that this thread is loading to play. `None` for
    /// any other song, such as a preview.
    pub fn request(
        &self,
        loader: Gc<AudioClipAsyncLoader>,
        data: Gc<IBeatmapLevelData>,
    ) -> Result<Option<SongRequest>> {
        let setup = self.setups().get(&thread::current().id()).cloned();
        let Some(setup) = setup else {
            return Ok(None);
        };
        let Some(loader) = loader.as_nonnull() else {
            return Ok(None);
        };
        if !is_played(setup.as_weak(), loader, data)? {
            return Ok(None);
        }
        // The method requests the song once each time that it continues. What it calls after that
        // counts as usual.
        self.set_setup(None);

        let Ok(files) = data.cast::<FileSystemBeatmapLevelData>() else {
            return Ok(None);
        };
        Ok(Some(SongRequest { loaded: self.find_loaded(loader, data, files)? }))
    }

    /// `task` is the request that `data` made. It may be null.
    pub fn loaded(&self, data: Gc<IBeatmapLevelData>, task: Gc<SongTask>) {
        if !task.is_null() {
            self.tasks().insert(address(data), address(task));
        }
    }

    /// The game removes `data` from its cache.
    pub fn evicted(&self, data: Gc<IBeatmapLevelData>) {
        self.tasks().remove(&address(data));
    }

    /// The task that `data` requested before, if its song is still loaded.
    fn find_loaded(
        &self,
        mut loader: NonNullGc<AudioClipAsyncLoader>,
        data: Gc<IBeatmapLevelData>,
        files: Gc<FileSystemBeatmapLevelData>,
    ) -> Result<Option<Gc<SongTask>>> {
        let requested = self.tasks().get(&address(data)).copied();
        let (Some(requested), Some(mut files)) = (requested, files.as_nonnull()) else {
            return Ok(None);
        };
        let path = files.get_songAudioClipPath().exception_text()?;
        let key = loader.GetCacheKey_Il2CppString1(path).exception_text()?;
        let cache = loader._cache.cast::<ReferenceCountingCache_2<i32, Gc<SongTask>>>()?;
        let mut cache = cache.as_nonnull().context("the audio clip loader has no cache")?;
        let mut cached: Gc<SongTask> = Gc::null();
        if !cache.TryGet(key, (&mut cached).into()).exception_text()? || address(cached) != requested {
            return Ok(None);
        }
        let count = cache.GetReferenceCount(key).exception_text()?;
        Ok((count > 0).then_some(cached))
    }

    /// Returns the one before.
    fn set_setup(
        &self,
        setup: Option<SafePtr<GameplayCoreSceneSetupData>>,
    ) -> Option<SafePtr<GameplayCoreSceneSetupData>> {
        let thread = thread::current().id();
        let mut setups = self.setups();
        match setup {
            Some(setup) => setups.insert(thread, setup),
            None => setups.remove(&thread),
        }
    }

    fn setups(&self) -> MutexGuard<'_, HashMap<ThreadId, SafePtr<GameplayCoreSceneSetupData>>> {
        self.setups.lock().expect("the setups lock is never poisoned")
    }

    fn tasks(&self) -> MutexGuard<'_, HashMap<usize, usize>> {
        self.tasks.lock().expect("the song tasks lock is never poisoned")
    }
}

/// From [`SongAudio::loading`].
pub struct Loading<'a> {
    audio: &'a SongAudio,
    previous: Option<SafePtr<GameplayCoreSceneSetupData>>,
}

impl Drop for Loading<'_> {
    fn drop(&mut self) {
        self.audio.set_setup(self.previous.take());
    }
}

/// A played level needs its song.
pub struct SongRequest {
    /// What it loaded before. `None` if the game has to load it, and then call
    /// [`SongAudio::loaded`].
    pub loaded: Option<Gc<SongTask>>,
}

/// Whether `data` is of the custom level in `setup`, and the game has it in its cache. The game's
/// eviction then tells us when it is gone.
fn is_played(
    mut setup: NonNullGc<GameplayCoreSceneSetupData>,
    loader: NonNullGc<AudioClipAsyncLoader>,
    data: Gc<IBeatmapLevelData>,
) -> Result<bool> {
    if data.is_null() || loader.as_gc() != setup._audioClipAsyncLoader {
        return Ok(false);
    }
    if data != setup.get_beatmapLevelData().exception_text()? {
        return Ok(false);
    }
    let level = GameLevel::of(setup.beatmapLevel);
    let Some(level) = level.as_ref().filter(|level| level.is_custom()) else {
        return Ok(false);
    };
    let Some(model) = setup._beatmapLevelsModel.as_ref() else {
        return Ok(false);
    };
    let Ok(level_loader) = model.levelLoader.cast::<BeatmapLevelLoader>() else {
        return Ok(false);
    };
    let Some(level_loader) = level_loader.as_ref() else {
        return Ok(false);
    };
    let Some(mut cache) = level_loader._loadedBeatmapLevelDataCache.as_nonnull() else {
        return Ok(false);
    };
    let mut cached: Gc<IBeatmapLevelData> = Gc::null();
    let is_cached = cache.TryGetFromCache(level.levelID, (&mut cached).into()).exception_text()?;
    Ok(is_cached && cached == data)
}

fn address<T>(object: Gc<T>) -> usize {
    object.get_pointer() as usize
}
