//! Where async code runs: lapiz's executor on the main thread, which has the
//! game's events and Unity, and a Tokio runtime for everything else.

use std::future::Future;
use std::sync::{LazyLock, RwLock};

use lapiz_rs::task::{UnityExecutor, tokio_builder};
use lapiz_rs::zenject::DiContainer;
use log::error;
use tokio::runtime::Runtime;

/// Its threads are attached to il2cpp, so it must not start before il2cpp has.
static BACKGROUND: LazyLock<Runtime> = LazyLock::new(|| {
    tokio_builder()
        .thread_name("songcore")
        .worker_threads(2)
        .build()
        .expect("the system can start threads")
});

/// The executor of the running game. A soft restart replaces it.
static MAIN: RwLock<Option<UnityExecutor>> = RwLock::new(None);

/// Binds the main-thread executor into the App container, which ticks it.
pub fn install(container: &mut DiContainer) {
    match UnityExecutor::install(container) {
        Ok(main) => *MAIN.write().expect("the executor lock is never poisoned") = Some(main),
        Err(e) => error!("Cannot bind the main-thread executor: {e}"),
    }
}

/// The main thread, or `None` before the game's App container exists. Work on
/// it is cancelled when that container is disposed. Keep the handle for work
/// that belongs to one run of the game.
pub fn main() -> Option<UnityExecutor> {
    MAIN.read()
        .expect("the executor lock is never poisoned")
        .clone()
}

/// Runs `future` in the background, whoever calls.
pub fn spawn(future: impl Future<Output = ()> + Send + 'static) {
    BACKGROUND.spawn(future);
}
