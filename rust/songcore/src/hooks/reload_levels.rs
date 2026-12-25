//! Answers the game's request to reload the custom levels with SongCore's own
//! repository, once it is not refreshing.

use std::sync::Arc;

use bs_cordl::GlobalNamespace::{BeatmapLevelsModel, BeatmapLevelsRepository};
use bs_cordl::System::Threading::{CancellationToken, CancellationTokenSource};
use bs_cordl::System::Threading::Tasks::Task_1;
use lapiz_rs::affinity_hook;
use lapiz_rs::coroutine::yield_now;
use lapiz_rs::task::IntoIl2CppTask;
use lapiz_rs::zenject::DiContainer;
use log::error;
use quest_hook::libil2cpp::{Gc, SafePtr};

use crate::hooks::completed_task;
use crate::songs::{self, RuntimeSongLoader, SongLoader};

pub fn install(container: &mut DiContainer) {
    install_in!(container, reload_levels);
}

/// Final, because it skips the original, see `note_spawn_lines`.
#[affinity_hook("", "BeatmapLevelsModel", "ReloadCustomLevelPackCollectionAsync", final)]
#[inject(RuntimeSongLoader)]
fn reload_levels(
    this: &mut BeatmapLevelsModel,
    token: CancellationToken,
) -> Gc<Task_1<Gc<BeatmapLevelsRepository>>> {
    let Some(songs) = songs::of(reload_levels.injected()) else {
        return reload_levels.original(this, token);
    };
    if !songs.are_songs_refreshing() {
        return completed_task(songs.packs.repository.as_gc());
    }

    let source = token._source.as_nonnull().map(SafePtr::new);
    let task = async move {
        songs.main.run(refreshed(songs.clone(), source)).await??;
        Ok::<_, lapiz_rs::Error>(songs.packs.repository.as_gc())
    }
    .into_il2cpp_task();
    match task {
        Ok(task) => task.into(),
        Err(error) => {
            error!("Cannot wait for the levels to refresh: {error}");
            Gc::null()
        }
    }
}

/// Waits until no refresh is running. Fails with C#'s
/// `OperationCanceledException` if `source`, which a token may not have, cancels.
/// Checks both every frame, on the main thread.
async fn refreshed(
    songs: Arc<SongLoader>,
    source: Option<SafePtr<CancellationTokenSource>>,
) -> lapiz_rs::Result<()> {
    while songs.are_songs_refreshing() {
        if let Some(source) = &source {
            let mut token = CancellationToken { _source: source.as_gc() };
            token.ThrowIfCancellationRequested()?;
        }
        yield_now().await;
    }
    Ok(())
}
