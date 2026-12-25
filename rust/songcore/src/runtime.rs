//! The Tokio runtime for everything that does not need the main thread. What
//! does runs on the `main` executor of `songs::SongLoader`.

use std::future::Future;
use std::sync::LazyLock;

use lapiz_rs::task::tokio_builder;
use tokio::runtime::Runtime;

/// Its threads are attached to il2cpp, so it must not start before il2cpp has.
/// Outlives a run of the game, because work may be on it when one ends.
static BACKGROUND: LazyLock<Runtime> = LazyLock::new(|| {
    tokio_builder()
        .thread_name("songcore")
        .worker_threads(2)
        .build()
        .expect("the system can start threads")
});

/// Runs `future` in the background, whoever calls.
pub fn spawn(future: impl Future<Output = ()> + Send + 'static) {
    BACKGROUND.spawn(future);
}
