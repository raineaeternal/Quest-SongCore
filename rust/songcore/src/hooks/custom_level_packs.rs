//! Puts SongCore's packs in the game's repositories, and makes the level list
//! wait for a running refresh.

use std::time::Duration;

use bs_cordl::GlobalNamespace::{BeatmapLevelsModel, BeatmapLevelsRepository};
use bs_cordl::System::Threading::Tasks::{TaskCompletionSource_1, Task_1};
use bs_cordl::System::Threading::{CancellationToken, CancellationTokenSource};
use log::error;
use quest_hook::hook;
use quest_hook::libil2cpp::thread::spawn_attached;
use quest_hook::libil2cpp::{Argument, Gc, Returned, SafePtr, Type};
use songcore_core::songs;

use crate::hooks::completed_task;

pub fn install() {
    install!(load_all_beatmap_level_packs, reload_custom_level_pack_collection,);
}

fn is_cancellation_requested(mut source: Gc<CancellationTokenSource>) -> bool {
    source.as_mut().is_some_and(|source| {
        source.get_IsCancellationRequested().unwrap_or_else(|error| {
            error!("get_IsCancellationRequested threw: {error:?}");
            false
        })
    })
}

/// A task that `run` completes on an attached thread.
fn start_task<T>(run: impl FnOnce() -> T + Send + 'static) -> Gc<Task_1<T>>
where
    T: Type + Argument + Returned + Send + 'static,
    for<'a> T: Type<Held<'a> = T>,
{
    let Some(mut source) = TaskCompletionSource_1::<T>::New_0().ok().filter(|source| !source.is_null()) else {
        return Gc::null();
    };
    let task = source.get_Task().unwrap_or_default();
    let source = SafePtr::new(source);
    spawn_attached(move || {
        let result = run();
        let mut source = source.as_weak();
        if let Some(source) = source.as_mut()
            && let Err(error) = source.TrySetResult(result)
        {
            error!("TrySetResult threw: {error:?}");
        }
    });
    task
}

#[hook("", "BeatmapLevelsModel", "LoadAllBeatmapLevelPacks")]
fn load_all_beatmap_level_packs(this: &mut BeatmapLevelsModel) {
    load_all_beatmap_level_packs.original(this);
    songs::set_all_loaded_repository(this._allLoadedBeatmapLevelsRepository);
}

fn repository() -> Gc<BeatmapLevelsRepository> {
    songs::instance().map(|host| host.repository()).unwrap_or_default()
}

#[hook("", "BeatmapLevelsModel", "ReloadCustomLevelPackCollectionAsync")]
fn reload_custom_level_pack_collection(
    this: &mut BeatmapLevelsModel,
    token: CancellationToken,
) -> Gc<Task_1<Gc<BeatmapLevelsRepository>>> {
    let _ = this;
    if songs::are_songs_loaded() && !songs::are_songs_refreshing() {
        return completed_task(repository());
    }
    // Make the player wait while songs load or refresh.
    let source = (!token._source.is_null()).then(|| SafePtr::new(token._source));
    start_task(move || {
        let cancelled = || {
            source
                .as_ref()
                .is_some_and(|source| is_cancellation_requested(source.as_weak()))
        };
        while songs::are_songs_refreshing() && !cancelled() {
            std::thread::sleep(Duration::from_millis(100));
        }
        repository()
    })
}
