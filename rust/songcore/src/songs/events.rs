//! What the C ABI tells mods about the levels and the level packs.

use bs_cordl::GlobalNamespace::BeatmapLevelsRepository;
use quest_hook::libil2cpp::Gc;

use super::Located;
use crate::event::Event;
use crate::main_thread;

/// The C++ `CustomBeatmapLevelsRepository`, passed to the pack events as the
/// C++ API passed its own copies. Only C++ runs the refresh, so only C++
/// supplies it.
#[derive(Clone, Copy)]
pub struct Repository(pub Gc<BeatmapLevelsRepository>);

pub static SONGS_WILL_REFRESH: Event<()> = Event::new();
pub static SONGS_LOADED: Event<Vec<Located>> = Event::new();
pub static CUSTOM_LEVEL_PACKS_WILL_REFRESH: Event<Repository> = Event::new();
pub static CUSTOM_LEVEL_PACKS_REFRESHED: Event<Repository> = Event::new();
pub static SONG_WILL_BE_DELETED: Event<Located> = Event::new();
pub static SONG_DELETED: Event<()> = Event::new();

/// What `RuntimeSongLoader::RefreshLevelPacks` reports at its two steps, on
/// the main thread, as the C++ ran them.
pub fn packs_will_refresh(repository: Repository) {
    main_thread::run_and_wait(move || CUSTOM_LEVEL_PACKS_WILL_REFRESH.invoke(&repository));
}

pub fn packs_refreshed(repository: Repository) {
    main_thread::run_and_wait(move || CUSTOM_LEVEL_PACKS_REFRESHED.invoke(&repository));
}
