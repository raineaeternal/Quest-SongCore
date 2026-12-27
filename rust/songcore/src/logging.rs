//! Sends the `log` macros to paper2, which the C++ also logs to.

use std::backtrace::Backtrace;
use std::panic;

use log::error;

/// Call this before anything logs. Earlier messages are lost.
pub fn init(tag: &str) {
    #[cfg(target_os = "android")]
    paper2_log::Paper2Logger::init_with_max_level(log::LevelFilter::Debug, Some(tag.to_owned()))
        .expect("nothing else in this library sets a logger");
    #[cfg(not(target_os = "android"))]
    let _ = tag;

    // Android discards stderr, where panics go by default.
    panic::set_hook(Box::new(|info| {
        error!("{info}\n{}", Backtrace::force_capture());
        // A panic ends the game, so write it out first.
        log::logger().flush();
    }));
}
