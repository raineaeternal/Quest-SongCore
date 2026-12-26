//! The level packs that the menu shows, and the repositories the game finds them in.
//!
//! After a refresh, [`Packs::prepare`] makes everything new in the background, and [`Packs::show`]
//! gives it to the game on the main thread. The packs and repositories themselves stay the same
//! objects, so whoever has one sees the new levels.
//!
//! There are two repositories: [`Packs::repository`] has our packs and those of mods, for when the
//! game asks for the custom levels. The game's own has these too, after the packs of the game.

use anyhow::{Context, Result};
use bs_cordl::GlobalNamespace::{
    BeatmapLevel, BeatmapLevelPack, BeatmapLevelsModel, BeatmapLevelsRepository,
};
use bs_cordl::System::Collections::Generic::List_1;
use bs_cordl::System::DateTime;
use bs_cordl::UnityEngine::Random;
use log::warn;
use quest_hook::libil2cpp::{
    Gc, Il2CppArray, Il2CppList, Il2CppString, NonNullGc, SafePtr,
};
use song_load_rs::Library;

use super::CustomLevel;
use super::repository::{add_pack, new_repository, replace_contents};
use crate::CUSTOM_PACK_PREFIX;
use crate::assets;
use crate::bridge::{sc_new_level_pack, sc_sprite_from_array};
use crate::registry::level_packs::LEVEL_PACKS;
use crate::runtime::{assert_background_thread, assert_main_thread};
use crate::utils::ExceptionText;

/// SongCore's own packs, and the repository with them. Lives as long as the
/// [`SongLoader`](super::SongLoader).
pub struct Packs {
    /// "Custom Levels". A `CustomLevelPack`, as is `wip`.
    levels: SafePtr<BeatmapLevelPack>,
    /// "Custom WIP Levels".
    wip: SafePtr<BeatmapLevelPack>,
    /// Has both, and those that mods register.
    pub repository: SafePtr<BeatmapLevelsRepository>,
}

impl Packs {
    /// Both packs, without levels until the first [`Self::show`]. Main thread.
    pub(super) fn new() -> Result<Self> {
        let cover = if has_evil_cover()? {
            assets::CUSTOM_LEVELS_COVER_EVIL
        } else {
            assets::CUSTOM_LEVELS_COVER
        };
        Ok(Packs {
            levels: new_pack(&format!("{CUSTOM_PACK_PREFIX}CustomLevels"), "Custom Levels", cover)?,
            wip: new_pack(
                &format!("{CUSTOM_PACK_PREFIX}CustomWIPLevels"),
                "Custom WIP Levels",
                assets::CUSTOM_WIP_LEVELS_COVER,
            )?,
            repository: SafePtr::new(new_repository()?),
        })
    }

    /// Makes what [`Self::show`] gives to the game: the levels in `library`, and the packs that
    /// mods have registered by now. Slow with many levels, so not for the main thread.
    pub(super) fn prepare(
        &self,
        library: &Library<CustomLevel>,
        model: &BeatmapLevelsModel,
    ) -> Result<NewPacks> {
        assert_background_thread();
        let levels = PackLevels::new(library, false)?;
        let wip = PackLevels::new(library, true)?;
        let mods = LEVEL_PACKS.all();

        // A repository is a list of packs, with maps to find a pack or level by its ID. The maps
        // are not updated when a pack gets other levels, so new levels need new maps.
        //
        // The game's repository, `shown`, is where it looks up every pack and level. The game
        // fills it with its own packs and does not know about ours, so we add them. It is a copy
        // that only we change, see `hooks/levels_repository.rs`.
        //
        // Our repository has no packs of the game. It is what the game gets when it asks for the
        // custom levels, see `hooks/reload_levels.rs`, and the menu shows its packs as those.
        //
        //   ours: Custom Levels, Custom WIP Levels, packs of mods
        //   all:  packs of the game + `ours`
        //
        // Both are made from nothing here, while the menu still reads the old ones. `show` then
        // moves the contents of `ours` to our repository, and those of `all` to the game's.
        let mut ours = new_repository()?;
        let mut all = new_repository()?;

        // Copy the game's own packs from its repository to `all`. Skip ours, which are there from
        // the last time and may be outdated. The next loop adds the current ones.
        let shown = model._allLoadedBeatmapLevelsRepository.as_nonnull().map(SafePtr::new);
        if let Some(shown) = &shown {
            let old_ours = self.repository._beatmapLevelPacks.as_slice();
            for pack in shown._beatmapLevelPacks.as_slice() {
                if old_ours.contains(pack) {
                    continue;
                }
                let Some(pack) = pack.as_nonnull() else { continue };
                let Some(levels) = pack._beatmapLevels.as_nonnull() else { continue };
                add_pack(&mut all, pack, levels)?;
            }
        }

        // Add our two packs and those of mods to both new repositories.
        for repository in [&mut ours, &mut all] {
            // With the new levels. The packs themselves still have the old ones until `show`.
            add_pack(repository, self.levels.as_weak(), levels.array.as_weak())?;
            add_pack(repository, self.wip.as_weak(), wip.array.as_weak())?;
            for pack in &mods {
                if let Some(levels) = pack._beatmapLevels.as_nonnull() {
                    add_pack(repository, pack.as_weak(), levels)?;
                }
            }
        }

        Ok(NewPacks {
            levels,
            wip,
            ours: SafePtr::new(ours),
            all: SafePtr::new(all),
            shown,
        })
    }

    /// Gives `new` to the game. Fast, as it only replaces references. Main thread, because the menu
    /// reads them without a lock.
    ///
    /// Returns `false` if the game has loaded its packs again since [`Self::prepare`]. It does not
    /// show ours then, until they are prepared again.
    pub(super) fn show(&self, new: &NewPacks, model: &BeatmapLevelsModel) -> bool {
        assert_main_thread();
        new.levels.put_in(&self.levels);
        new.wip.put_in(&self.wip);
        replace_contents(&mut self.repository.as_weak(), &new.ours);

        let mut shown = model._allLoadedBeatmapLevelsRepository;
        match &new.shown {
            Some(prepared) if prepared.as_gc() == shown => {
                replace_contents(&mut shown, &new.all);
                true
            }
            None if shown.is_null() => {
                warn!("The game has no level packs yet, so it does not find the custom ones");
                true
            }
            // The game has another one by now.
            _ => false,
        }
    }
}

/// Everything that the game gets after a refresh. From [`Packs::prepare`], for [`Packs::show`].
pub(super) struct NewPacks {
    /// For [`Packs::levels`].
    levels: PackLevels,
    /// For [`Packs::wip`].
    wip: PackLevels,
    /// The new contents of [`Packs::repository`].
    ours: SafePtr<BeatmapLevelsRepository>,
    /// The new contents of `shown`.
    all: SafePtr<BeatmapLevelsRepository>,
    /// The game's repository, with every pack. `None` if it had none yet.
    shown: Option<SafePtr<BeatmapLevelsRepository>>,
}

/// The levels of one pack, sorted by name. A pack has the same levels in two collections.
struct PackLevels {
    /// For `_beatmapLevels`.
    array: SafePtr<Il2CppArray<Gc<BeatmapLevel>>>,
    /// For `_allBeatmapLevels`.
    list: SafePtr<List_1<Gc<BeatmapLevel>>>,
}

impl PackLevels {
    /// The levels in `library` that are WIP, or those that are not. Slow with many levels.
    fn new(library: &Library<CustomLevel>, wip: bool) -> Result<Self> {
        // Sorting many levels there would drop frames.
        assert_background_thread();
        let levels = library.all().iter().filter(|level| level.wip == wip);
        // The library keeps them alive.
        let mut levels: Vec<_> = levels.map(|level| level.object.as_weak()).collect();
        // The game compares UTF-16, so this does too.
        levels.sort_by(|a, b| a.songName.as_utf16().cmp(b.songName.as_utf16()));

        let array = Il2CppArray::new(levels.iter().map(NonNullGc::as_gc));
        let list = Il2CppList::<Gc<BeatmapLevel>>::from_items(levels.iter().map(NonNullGc::as_gc));
        let list: Gc<List_1<Gc<BeatmapLevel>>> = list.cast()?;
        Ok(PackLevels {
            array: array.into_safe_ptr(),
            list: list.into_safe_ptr(),
        })
    }

    /// Replaces the levels in `pack`. Main thread, because the menu reads them without a lock.
    fn put_in(&self, pack: &SafePtr<BeatmapLevelPack>) {
        // The menu would see one collection with the old levels and one with the new.
        assert_main_thread();
        let mut pack = pack.as_weak();
        set_field!(pack._beatmapLevels = self.array.as_gc());
        set_field!(pack._allBeatmapLevels = self.list.as_gc());
    }
}

/// Whether to use the other cover for "Custom Levels": on April 1st, and otherwise one time in 20.
/// Main thread.
fn has_evil_cover() -> Result<bool> {
    // Unity's `Random` only works there.
    assert_main_thread();
    let mut now = DateTime::get_Now().exception_text()?;
    let month = now.get_Month().exception_text()?;
    let day = now.get_Day().exception_text()?;
    let chance = Random::Range_i32_i32_1(0, 20).exception_text()?;
    Ok((month, day) == (4, 1) || chance == 0)
}

/// A pack without levels. `cover` is the contents of an image file. Main thread.
fn new_pack(id: &str, name: &str, cover: &[u8]) -> Result<SafePtr<BeatmapLevelPack>> {
    // Unity only makes sprites there.
    assert_main_thread();
    // SAFETY: `cover` is readable, and the strings and the sprite are live.
    let pack = unsafe {
        let cover = sc_sprite_from_array(cover.as_ptr(), cover.len());
        sc_new_level_pack(Il2CppString::new(id), Il2CppString::new(name), cover)
    };
    let pack = NonNullGc::new(pack).with_context(|| format!("the pack '{name}' is null"))?;
    Ok(SafePtr::new(pack))
}
