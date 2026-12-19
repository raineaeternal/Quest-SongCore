//! `BSML::MainThreadScheduler`.

use std::ffi::c_void;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use crate::ffi;

type Job = Box<dyn FnOnce() + Send>;

extern "C" fn run_job(context: *mut c_void) {
    // SAFETY: `schedule` leaked exactly this box, and the scheduler runs each
    // job once.
    let job = unsafe { Box::from_raw(context.cast::<Job>()) };
    job();
}

/// Runs `job` on the main thread during a later frame.
pub fn schedule(job: impl FnOnce() + Send + 'static) {
    let job: Box<Job> = Box::new(Box::new(job));
    unsafe { ffi::sc_main_thread_schedule(run_job, Box::into_raw(job).cast()) }
}

struct Until {
    until: Box<dyn FnMut() -> bool + Send>,
    job: Option<Job>,
}

extern "C" fn check_until(context: *mut c_void) -> bool {
    // SAFETY: `schedule_until` leaked this box; it is freed only by `run_until`.
    let until = unsafe { &mut *context.cast::<Until>() };
    (until.until)()
}

extern "C" fn run_until(context: *mut c_void) {
    // SAFETY: as in `check_until`; the scheduler runs the job once, after the
    // last check.
    let mut until = unsafe { Box::from_raw(context.cast::<Until>()) };
    if let Some(job) = until.job.take() {
        job();
    }
}

/// Runs `job` on the main thread once `until` returns true. `until` is
/// checked every frame.
pub fn schedule_until(
    until: impl FnMut() -> bool + Send + 'static,
    job: impl FnOnce() + Send + 'static,
) {
    let context = Box::new(Until {
        until: Box::new(until),
        job: Some(Box::new(job)),
    });
    unsafe {
        ffi::sc_main_thread_schedule_until(check_until, run_until, Box::into_raw(context).cast())
    }
}

/// Runs `job` on the main thread and waits for it, polling every 10ms as the
/// C++ event wrapper does. Never call this from the main thread.
pub fn run_and_wait(job: impl FnOnce() + Send + 'static) {
    let done = Arc::new(AtomicBool::new(false));
    let finished = done.clone();
    schedule(move || {
        job();
        finished.store(true, Ordering::Release);
    });
    while !done.load(Ordering::Acquire) {
        std::thread::sleep(Duration::from_millis(10));
    }
}
