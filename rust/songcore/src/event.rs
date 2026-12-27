//! `unordered_event_callback`: subscribers run in no particular order, and a
//! subscriber may unsubscribe itself while the event runs. The C ABI hands
//! handles for these in `api`; they replace the events the C++ API used to run.

use std::sync::Arc;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};

type Callback<A> = Arc<dyn Fn(&A) + Send + Sync>;

pub struct Event<A> {
    subscribers: Mutex<Vec<(u64, Callback<A>)>>,
    next: AtomicU64,
}

impl<A> Event<A> {
    pub const fn new() -> Self {
        Self {
            subscribers: Mutex::new(Vec::new()),
            next: AtomicU64::new(1),
        }
    }

    /// Returns the handle [`Self::unsubscribe`] takes. Never 0.
    pub fn subscribe(&self, callback: impl Fn(&A) + Send + Sync + 'static) -> u64 {
        let id = self.next.fetch_add(1, Ordering::Relaxed);
        self.subscribers
            .lock()
            .expect("the event lock is never poisoned")
            .push((id, Arc::new(callback)));
        id
    }

    pub fn unsubscribe(&self, id: u64) -> bool {
        let mut subscribers = self
            .subscribers
            .lock()
            .expect("the event lock is never poisoned");
        let before = subscribers.len();
        subscribers.retain(|(other, _)| *other != id);
        subscribers.len() != before
    }

    pub fn invoke(&self, args: &A) {
        // Copied, because a handler may subscribe or unsubscribe.
        let subscribers: Vec<Callback<A>> = self
            .subscribers
            .lock()
            .expect("the event lock is never poisoned")
            .iter()
            .map(|(_, callback)| callback.clone())
            .collect();
        for callback in subscribers {
            callback(args);
        }
    }
}

impl<A> Default for Event<A> {
    fn default() -> Self {
        Self::new()
    }
}
