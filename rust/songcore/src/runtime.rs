//! The threads for everything that does not need the main thread. What does runs on the
//! `main` executor of `songs::SongLoader`. The asserts check that each is where it belongs.

use std::future::Future;
use std::io;

use bs_cordl::UnityEngine::Object;
use lapiz_rs::task::tokio_builder;
use log::error;
use tokio::task::spawn_blocking;

/// A Tokio runtime whose threads are attached to il2cpp. Make it once il2cpp has started.
pub struct Runtime(
    /// An `Option` only so that `drop` can move it out: shutting down without waiting
    /// takes it by value.
    Option<tokio::runtime::Runtime>,
);

impl Runtime {
    pub fn new() -> io::Result<Self> {
        let runtime = tokio_builder().thread_name("songcore").worker_threads(2).build()?;
        Ok(Runtime(Some(runtime)))
    }

    /// Runs `future` in the background, whoever calls.
    pub fn spawn(&self, future: impl Future<Output = ()> + Send + 'static) {
        if let Some(runtime) = &self.0 {
            runtime.spawn(future);
        }
    }
}

impl Drop for Runtime {
    /// Does not wait for the threads, because this may run on one of them.
    fn drop(&mut self) {
        if let Some(runtime) = self.0.take() {
            runtime.shutdown_background();
        }
    }
}

/// Runs `work`, which blocks or takes long, on a thread where it holds up nothing else. Only from a
/// task of a [`Runtime`].
pub async fn blocking<R: Send + 'static>(work: impl FnOnce() -> R + Send + 'static) -> R {
    spawn_blocking(work).await.expect("background work does not panic")
}

/// For code that does not work on another thread: it calls a Unity API, or changes what the game
/// reads there without a lock. Only checked in debug builds, where being wrong aborts the game.
#[track_caller]
pub fn assert_main_thread() {
    if cfg!(debug_assertions) {
        assert!(is_main_thread().unwrap_or(true), "this must run on the main thread");
    }
}

/// For code that blocks or takes long, which would freeze the game on the main thread. As
/// [`assert_main_thread`].
#[track_caller]
pub fn assert_background_thread() {
    if cfg!(debug_assertions) {
        assert!(!is_main_thread().unwrap_or(false), "this must not run on the main thread");
    }
}

/// `None` after logging an error, if Unity does not say.
fn is_main_thread() -> Option<bool> {
    Object::CurrentThreadIsMainThread()
        .inspect_err(|error| error!("Cannot tell whether this is the main thread: {error}"))
        .ok()
}
