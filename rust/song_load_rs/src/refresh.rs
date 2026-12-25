//! Deciding when to refresh the levels.

/// A refresh to run.
#[derive(Debug, PartialEq)]
pub struct Refresh<D> {
    /// Whether to reload every level, or only load new ones.
    pub full: bool,
    /// Who to tell when it is done.
    pub done: Vec<D>,
}

/// Runs one refresh at a time. Those requested meanwhile become a single one
/// after it.
#[derive(Debug)]
pub struct RefreshQueue<D> {
    running: bool,
    next: Option<Refresh<D>>,
}

impl<D> RefreshQueue<D> {
    pub const fn new() -> Self {
        RefreshQueue {
            running: false,
            next: None,
        }
    }

    /// Returns the refresh if the caller has to run it now, and then call
    /// [`RefreshQueue::finish`].
    pub fn request(&mut self, full: bool, done: D) -> Option<Refresh<D>> {
        let mut refresh = Refresh {
            full,
            done: vec![done],
        };
        if !self.running {
            self.running = true;
            return Some(refresh);
        }
        if let Some(mut waiting) = self.next.take() {
            refresh.full |= waiting.full;
            waiting.done.append(&mut refresh.done);
            refresh.done = waiting.done;
        }
        self.next = Some(refresh);
        None
    }

    /// Whether a refresh is running.
    pub fn running(&self) -> bool {
        self.running
    }

    /// Ends the running refresh. Returns the next one, for the caller to run.
    pub fn finish(&mut self) -> Option<Refresh<D>> {
        let next = self.next.take();
        self.running = next.is_some();
        next
    }
}

impl<D> Default for RefreshQueue<D> {
    fn default() -> Self {
        Self::new()
    }
}
