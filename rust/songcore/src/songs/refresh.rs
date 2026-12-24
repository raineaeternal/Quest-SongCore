//! Refreshing the levels: `song_load_rs` finds and loads them, and this tells
//! the game, the progress bar and the mods.

use std::path::PathBuf;
use std::sync::{Mutex, MutexGuard};
use std::time::Instant;

use log::{info, warn};
use song_load_rs::loader::Progress;
use song_load_rs::refresh::{Refresh, RefreshQueue};
use tokio::task::spawn_blocking;

use super::completion::{Completion, Done};
use super::events::{SONGS_LOADED, SONGS_WILL_REFRESH};
use super::host::{self, Host};
use super::library::{SONGS, all, load};
use crate::bridge::{
    CSong, sc_song_loaded, sc_songs_found, sc_songs_loaded, sc_songs_publish, sc_songs_will_refresh,
};
use crate::config::CONFIG;
use crate::runtime;

static REFRESHES: Mutex<RefreshQueue<Host, Done>> = Mutex::new(RefreshQueue::new());

fn refreshes() -> MutexGuard<'static, RefreshQueue<Host, Done>> {
    REFRESHES.lock().expect("the queue lock is never poisoned")
}

/// Whether a refresh is running or queued, whichever language started it.
pub fn are_songs_refreshing() -> bool {
    refreshes().running()
}

/// Loads new levels in the background, or all of them again if `full`. While a
/// refresh is running, this queues another.
pub fn refresh(host: Host, full: bool, done: Done) {
    host::remember(host.clone());
    let refresh = refreshes().request(full, host, done);
    if let Some(refresh) = refresh {
        runtime::spawn(run(refresh));
    }
}

/// [`refresh`] on the last `RuntimeSongLoader`.
pub fn refresh_remembered(full: bool) -> Completion {
    Completion::of("refresh songs", |host, done| refresh(host, full, done))
}

async fn run(first: Refresh<Host, Done>) {
    let mut next = Some(first);
    while let Some(refresh) = next {
        if let Err(error) = refresh_now(&refresh.target, refresh.full).await {
            // A soft restart. The new game asks for a refresh of its own.
            warn!("Stopped refreshing songs: {error}");
        }
        next = refreshes().finish();
        for done in refresh.done {
            done();
        }
    }
}

/// Fails if the game that `host` belongs to ends meanwhile.
async fn refresh_now(host: &Host, full: bool) -> lapiz_rs::Result<()> {
    let started = Instant::now();
    let owner = host.owner.clone();
    host.main
        .run(async move {
            // The C ABI events, then the C++'s own and its bookkeeping.
            SONGS_WILL_REFRESH.invoke(&());
            // SAFETY: `owner` is alive, and this is the main thread.
            unsafe { sc_songs_will_refresh(owner.as_gc()) };
        })
        .await?;

    // Moved into the loading threads, to keep the loader's objects alive there.
    let game = host.clone();
    let summary = SONGS
        .refresh(
            roots(),
            full,
            move |path, wip| load(&game.loader, path, wip),
            |progress| show_progress(host, progress),
        )
        .await;
    info!(
        "Loaded {} new levels of {} in {:?}",
        summary.loaded,
        summary.total,
        started.elapsed()
    );

    publish(host).await?;
    info!("Refreshed in {:?}", started.elapsed());
    Ok(())
}

/// The configured folders, and whether each is for WIP levels.
fn roots() -> Vec<(PathBuf, bool)> {
    let config = CONFIG.read().expect("the config lock is never poisoned");
    [false, true]
        .into_iter()
        .flat_map(|wip| config.level_paths(wip).iter().map(move |path| (path.clone(), wip)))
        .collect()
}

/// Updates the counts that the progress bar shows.
fn show_progress(host: &Host, progress: Progress) {
    let owner = host.owner.as_gc();
    // SAFETY: `host` keeps the owner alive, and these only set atomics.
    unsafe {
        match progress {
            Progress::Found { loaded, total } => sc_songs_found(owner, loaded, total),
            Progress::Tried => sc_song_loaded(owner),
        }
    }
}

/// Gives the levels to the mods, then to C++ for the level packs and its events.
async fn publish(host: &Host) -> lapiz_rs::Result<()> {
    let levels = all();
    let sent = levels.clone();
    host.main
        .run(async move { SONGS_LOADED.invoke(&sent) })
        .await?;

    // Sorts every level, which would drop frames on the main thread.
    let owner = host.owner.clone();
    spawn_blocking(move || {
        let songs: Vec<_> = levels
            .iter()
            .map(|(path, level)| CSong::new(path, level.wip, level.object.object.as_gc()))
            .collect();
        // SAFETY: `owner` and `levels` outlive the call.
        unsafe { sc_songs_loaded(owner.as_gc(), songs.as_ptr(), songs.len()) };
    })
    .await
    .expect("filling the packs does not panic");

    let owner = host.owner.clone();
    host.main
        // SAFETY: `owner` is alive, and this is the main thread.
        .run(async move { unsafe { sc_songs_publish(owner.as_gc()) } })
        .await
}
