//! How far a refresh is.

use std::sync::atomic::{AtomicU64, Ordering::Relaxed};

/// How many levels have finished, and how many there are. One number, so that both always fit
/// together: finished in the upper half, and the total in the lower.
///
/// Levels load while folders are still listed, so the total starts as the folders that could be
/// levels. Those that are not are taken off again.
#[derive(Debug, Default)]
pub struct Progress(AtomicU64);

impl Progress {
    const FINISHED: u64 = 1 << 32;

    pub fn reset(&self) {
        self.0.store(0, Relaxed);
    }

    /// Adds folders that could be levels.
    pub fn expect(&self, folders: usize) {
        self.0.fetch_add(folders as u64, Relaxed);
    }

    /// Finishes a folder that had `levels`. `expected` is whether [`Self::expect`] counted it.
    pub fn finish(&self, expected: bool, levels: usize) {
        let added = levels as u64 * (Self::FINISHED + 1);
        // Wraps if the total goes down, and adding that wraps back.
        self.0.fetch_add(added.wrapping_sub(expected.into()), Relaxed);
    }

    pub fn get(&self) -> (usize, usize) {
        let value = self.0.load(Relaxed);
        ((value / Self::FINISHED) as usize, (value % Self::FINISHED) as usize)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn total_ends_as_the_number_of_levels() {
        let progress = Progress::default();
        progress.expect(3);
        assert_eq!(progress.get(), (0, 3));
        progress.finish(true, 1);
        assert_eq!(progress.get(), (1, 3));
        // Not a level.
        progress.finish(true, 0);
        assert_eq!(progress.get(), (1, 2));
        // A level in another.
        progress.finish(false, 1);
        assert_eq!(progress.get(), (2, 3));
        progress.finish(true, 1);
        assert_eq!(progress.get(), (3, 3));
    }
}
