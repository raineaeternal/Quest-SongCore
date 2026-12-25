//! Waiting for a refresh or deletion.

use std::sync::{Arc, Condvar, Mutex, MutexGuard};

use log::warn;

use super::host::{Host, read_last_host};

/// Runs when the work is done, on the thread that did it.
pub type Done = Box<dyn FnOnce() + Send>;

/// A refresh or deletion that a C ABI caller can wait for.
#[derive(Clone, Default)]
pub struct Completion(Arc<(Mutex<bool>, Condvar)>);

impl Completion {
    /// Runs `start` with the last `RuntimeSongLoader` and what it has to call
    /// when done. Without one, there is nothing to wait for.
    pub(super) fn of(work: &str, start: impl FnOnce(Host, Done)) -> Self {
        let Some(host) = read_last_host() else {
            warn!("Cannot {work}, no song loader has started yet");
            return Self::done();
        };
        let completion = Self::default();
        let finished = completion.clone();
        start(host, Box::new(move || finished.finish()));
        completion
    }

    fn lock(&self) -> MutexGuard<'_, bool> {
        self.0.0.lock().expect("the completion lock is never poisoned")
    }

    fn finish(&self) {
        *self.lock() = true;
        self.0.1.notify_all();
    }

    pub fn is_done(&self) -> bool {
        *self.lock()
    }

    pub fn wait(&self) {
        let _done = self
            .0
            .1
            .wait_while(self.lock(), |done| !*done)
            .expect("the completion lock is never poisoned");
    }

    pub fn done() -> Self {
        let completion = Self::default();
        completion.finish();
        completion
    }
}
