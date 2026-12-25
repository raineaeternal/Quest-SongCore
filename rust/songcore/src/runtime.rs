//! The threads for everything that does not need the main thread. What does runs on the
//! `main` executor of `songs::SongLoader`.

use std::future::Future;
use std::io;

use lapiz_rs::task::tokio_builder;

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
