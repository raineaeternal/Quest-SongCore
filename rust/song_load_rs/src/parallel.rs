//! Running many small blocking jobs.

use std::iter;
use std::sync::{Arc, Mutex};

use futures_util::future::join_all;
use tokio::task::spawn_blocking;
use tokio_util::sync::CancellationToken;

/// Calls `run` with each item, on up to `threads` blocking threads, and returns the results
/// in any order. Starts no more of them once `cancelled`.
///
/// Each thread takes the next item when it is done with one. So no thread is idle while there
/// are items, and none has to be woken for each.
pub async fn run_all<T, R>(
    items: Vec<T>,
    threads: usize,
    cancelled: &CancellationToken,
    run: impl Fn(T) -> R + Send + Sync + 'static,
) -> Vec<R>
where
    T: Send + 'static,
    R: Send + 'static,
{
    // Without a thread, no item would run, and nobody would notice.
    assert!(threads > 0);
    let threads = threads.min(items.len());
    let shared = Arc::new((Mutex::new(items.into_iter()), run));
    let workers = iter::repeat_with(|| {
        let shared = shared.clone();
        let cancelled = cancelled.clone();
        spawn_blocking(move || {
            let (items, run) = &*shared;
            let mut done = Vec::new();
            while !cancelled.is_cancelled() {
                // Only locked for this line, so the others can go on while `run` does.
                let next = items.lock().expect("the queue lock is never poisoned").next();
                let Some(item) = next else { break };
                done.push(run(item));
            }
            done
        })
    });
    let done = join_all(workers.take(threads)).await;
    done.into_iter().flat_map(|done| done.expect("a job does not panic")).collect()
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};

    use super::*;

    #[tokio::test]
    async fn runs_every_item_once() {
        for count in [0, 1, 7, 100] {
            let token = CancellationToken::new();
            let mut done = run_all((0..count).collect(), 3, &token, |item| item * 2).await;
            done.sort();
            assert_eq!(done, (0..count).map(|item| item * 2).collect::<Vec<_>>());
        }
    }

    #[tokio::test]
    async fn starts_no_more_when_cancelled() {
        let token = CancellationToken::new();
        let started = Arc::new(AtomicUsize::new(0));
        let cancel = token.clone();
        let count = started.clone();
        let done = run_all((0..100).collect(), 1, &token, move |item: i32| {
            if count.fetch_add(1, SeqCst) == 4 {
                cancel.cancel();
            }
            item
        })
        .await;
        // The one that was running finishes.
        assert_eq!(done, [0, 1, 2, 3, 4]);
        assert_eq!(started.load(SeqCst), 5);
    }
}
