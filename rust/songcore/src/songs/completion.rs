//! Waiting for a refresh or deletion.

use std::sync::{Arc, Condvar, Mutex, MutexGuard};

/// A refresh or deletion that a caller can wait for.
#[derive(Clone, Default)]
pub struct Completion(Arc<(Mutex<bool>, Condvar)>);

impl Completion {
    fn lock(&self) -> MutexGuard<'_, bool> {
        self.0.0.lock().expect("the completion lock is never poisoned")
    }

    /// Wakes those that wait for this or a clone of it.
    pub(super) fn finish(&self) {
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

    /// For when there is nothing to wait for.
    pub fn done() -> Self {
        let completion = Self::default();
        completion.finish();
        completion
    }
}
