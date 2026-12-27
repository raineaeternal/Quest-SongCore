//! Answers the game's request to reload the custom levels with SongCore's own
//! repository, once the first refresh is done.

use std::sync::Arc;

use bs_cordl::GlobalNamespace::{BeatmapLevelsModel, BeatmapLevelsRepository};
use bs_cordl::System::Threading::Tasks::Task_1;
use bs_cordl::System::Threading::{CancellationToken, CancellationTokenSource};
use lapiz_rs::affinity_hook;
use lapiz_rs::coroutine::yield_now;
use lapiz_rs::task::IntoIl2CppTask;
use lapiz_rs::zenject::DiContainer;
use log::error;
use quest_hook::libil2cpp::{Gc, SafePtr};

use crate::hooks::completed_task;
use crate::runtime::assert_main_thread;
use crate::songs::{RuntimeSongLoader, SongLoader};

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
    let Some(songs) = SongLoader::of(reload_levels.injected()) else {
        return reload_levels.original(this, token);
    };
    if !is_loading(&songs) {
        return completed_task(songs.packs.repository.as_gc().type_cast());
    }

    let source = token._source.as_nonnull().map(SafePtr::new);
    let task = async move {
        songs.main.run(loaded(songs.clone(), source)).await??;
        let repository: Gc<BeatmapLevelsRepository> = songs.packs.repository.as_gc().type_cast();
        Ok::<_, lapiz_rs::Error>(repository)
    }
    .into_il2cpp_task();
    match task {
        Ok(task) => task.into(),
        Err(error) => {
            error!("Cannot wait for the levels: {error}");
            Gc::null()
        }
    }
}

/// Whether there are no levels yet, but will be. Later refreshes put theirs in the same
/// repository, and tell the menu.
fn is_loading(songs: &SongLoader) -> bool {
    songs.library().is_none() && songs.is_refreshing()
}

/// Waits for the first levels. Fails with C#'s
/// `OperationCanceledException` if `source`, which a token may not have, cancels.
/// Checks both every frame, on the main thread.
async fn loaded(
    songs: Arc<SongLoader>,
    source: Option<SafePtr<CancellationTokenSource>>,
) -> lapiz_rs::Result<()> {
    // Only there does `yield_now` wait for the next frame.
    assert_main_thread();
    while is_loading(&songs) {
        if let Some(source) = &source {
            let mut token = CancellationToken { _source: source.as_gc() };
            token.ThrowIfCancellationRequested()?;
        }
        yield_now().await;
    }
    Ok(())
}
