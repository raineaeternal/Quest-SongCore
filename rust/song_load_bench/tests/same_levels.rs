//! The comparison is only fair if every version loads the same.

use song_load_bench::fixture::{Fixture, SONG_SECONDS};
use song_load_bench::{Async, Loader, Original, Raine, Summary};

fn load<L: Loader>(fixture: &Fixture) -> Summary {
    let _ = std::fs::remove_file(fixture.cache_file());
    L::start(fixture, 8).refresh_new();
    // With the cache too.
    let mut loader = L::start(fixture, 8);
    loader.refresh_new();
    let levels = loader.summary();
    assert_eq!(levels.len(), 20);

    // An edit does not change the contents, but forgetting must be undone.
    loader.forget(&fixture.level(3));
    assert_eq!(loader.summary().len(), 19);
    loader.refresh_new();
    assert_eq!(loader.summary(), levels);
    fixture.touch(3).unwrap();
    loader.refresh_changed();
    assert_eq!(loader.summary(), levels);
    loader.refresh_folder(&fixture.level(3));
    assert_eq!(loader.summary(), levels);
    levels
}

#[test]
fn all_versions_load_the_same_levels() {
    let fixture = Fixture::new(20).unwrap();
    let levels = load::<Original>(&fixture);
    assert!(levels.values().all(|(_, seconds)| *seconds == SONG_SECONDS));
    assert_eq!(load::<Raine>(&fixture), levels);
    assert_eq!(load::<Async>(&fixture), levels);
}
