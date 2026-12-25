//! What is measured: one refresh each, after untimed preparation.

use std::fs;
use std::path::Path;
use std::time::{Duration, Instant};

use crate::fixture::Fixture;
use crate::loader::Loader;

#[derive(Clone, Copy, Debug)]
pub enum Scenario {
    /// The first start ever: every level is hashed.
    FirstStart,
    /// Every later start: the hashes are in the cache file.
    LaterStart,
    /// Looking for new levels when there are none.
    NothingNew,
    /// One level was downloaded.
    OneNew,
    /// One level was edited, but it is not known which.
    OneChanged,
    /// The same, if its folder is known.
    OneFolder,
}

impl Scenario {
    pub const ALL: [Self; 6] = [
        Scenario::FirstStart,
        Scenario::LaterStart,
        Scenario::NothingNew,
        Scenario::OneNew,
        Scenario::OneChanged,
        Scenario::OneFolder,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Scenario::FirstStart => "first_start",
            Scenario::LaterStart => "later_start",
            Scenario::NothingNew => "nothing_new",
            Scenario::OneNew => "one_new",
            Scenario::OneChanged => "one_changed",
            Scenario::OneFolder => "one_folder",
        }
    }
}

/// A version that is ready to run a scenario again and again.
pub struct Runner<'a, L> {
    scenario: Scenario,
    fixture: &'a Fixture,
    threads: usize,
    loader: L,
}

impl<'a, L: Loader> Runner<'a, L> {
    /// Loads every level.
    pub fn new(scenario: Scenario, fixture: &'a Fixture, threads: usize) -> Self {
        // Each version has a cache of its own.
        forget_cache(fixture);
        let mut loader = L::start(fixture, threads);
        loader.refresh_new();
        Runner { scenario, fixture, threads, loader }
    }

    /// How long one refresh took, without its preparation. `None` if `L` cannot do it.
    pub fn run(&mut self) -> Option<Duration> {
        let Runner { scenario, fixture, threads, ref mut loader } = *self;
        let level = fixture.level(0);
        match scenario {
            Scenario::FirstStart => forget_cache(fixture),
            Scenario::LaterStart | Scenario::NothingNew => {}
            Scenario::OneNew => {
                loader.forget(&level);
                // Or its hash would still be cached.
                fixture.touch(0).expect("the level exists");
            }
            Scenario::OneChanged | Scenario::OneFolder => {
                fixture.touch(0).expect("the level exists");
            }
        }

        // For `requests.py`, which looks for these in the output of strace.
        let _ = Path::new("/bench-begin").exists();
        let start = Instant::now();
        let mut is_supported = true;
        let mut started = None;
        match scenario {
            // With `start`, because the sync versions read the cache there.
            Scenario::FirstStart | Scenario::LaterStart => {
                started.insert(L::start(fixture, threads)).refresh_new();
            }
            Scenario::NothingNew | Scenario::OneNew => loader.refresh_new(),
            Scenario::OneChanged => loader.refresh_changed(),
            Scenario::OneFolder => is_supported = loader.refresh_folder(&level),
        }
        let time = start.elapsed();
        let _ = Path::new("/bench-end").exists();
        is_supported.then_some(time)
    }
}

fn forget_cache(fixture: &Fixture) {
    // It is missing at first.
    let _ = fs::remove_file(fixture.cache_file());
}
