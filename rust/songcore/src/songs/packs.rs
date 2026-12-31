//! The level packs that the menu shows, and the repositories the game finds them in.
//!
//! After a refresh, [`Packs::prepare`] makes everything new in the background, and [`Packs::show`]
//! gives it to the game on the main thread. The packs and repositories themselves stay the same
//! objects, so whoever has one sees the new levels.
//!
//! There are two repositories: [`Packs::repository`] has our packs and those of mods, for when the
//! game asks for the custom levels. The game's own has these too, after the packs of the game.

use anyhow::Result;
use bs_cordl::System::DateTime;
use bs_cordl::UnityEngine::Random;
use log::warn;
use quest_hook::libil2cpp::SafePtr;
use song_load_rs::Library;

use super::CustomLevel;
use crate::CUSTOM_PACK_PREFIX;
use crate::assets;
use crate::beatmap::{LevelPack, LevelsModel, LevelsRepository, PackLevels};
use crate::registry::level_packs::LEVEL_PACKS;
use crate::runtime::{assert_background_thread, assert_main_thread};
use crate::utils::ExceptionText;

/// SongCore's own packs, and the repository with them. Lives as long as the
/// [`SongLoader`](super::SongLoader).
pub struct Packs {
    /// "Custom Levels". A `CustomLevelPack`, as is `wip`.
    levels: SafePtr<LevelPack>,
    /// "Custom WIP Levels".
    wip: SafePtr<LevelPack>,
    /// Has both, and those that mods register.
    pub repository: SafePtr<LevelsRepository>,
}

impl Packs {
    /// Both packs, without levels until the first [`Self::show`]. Main thread.
    pub(super) fn new() -> Result<Self> {
        let cover = if has_evil_cover()? {
            assets::CUSTOM_LEVELS_COVER_EVIL
        } else {
            assets::CUSTOM_LEVELS_COVER
        };
        let levels_id = format!("{CUSTOM_PACK_PREFIX}CustomLevels");
        let wip_id = format!("{CUSTOM_PACK_PREFIX}CustomWIPLevels");
        let wip_cover = assets::CUSTOM_WIP_LEVELS_COVER;
        Ok(Packs {
            levels: LevelPack::new(&levels_id, "Custom Levels", cover)?.into_safe_ptr(),
            wip: LevelPack::new(&wip_id, "Custom WIP Levels", wip_cover)?.into_safe_ptr(),
            repository: LevelsRepository::new()?.into_safe_ptr(),
        })
    }

    /// Makes everything that [`Self::show`] gives to the game, without changing what the menu shows
    /// now:
    ///
    /// - The new levels of "Custom Levels" and "Custom WIP Levels", from `library`, sorted by name.
    /// - The new contents of [`Self::repository`]: our two packs, then those that mods have
    ///   registered by now.
    /// - The new contents of the game's repository, from `model`: the packs of the game, then the
    ///   same ones as in ours.
    ///
    /// A refresh calls this after it has loaded the levels, but only if a level or a pack changed, or
    /// if it is the first one. It sorts every level and adds each to both repositories, which is slow
    /// with many levels. So this runs in the background, and only [`Self::show`] needs the main
    /// thread.
    ///
    /// The result is for the game's repository as it is now. If the game loads its packs again before
    /// [`Self::show`], that one returns `false`, and the refresh requests another one. If the game has
    /// no repository yet, the result only has ours.
    ///
    /// Fails if the game throws an exception. The menu then keeps what it has.
    pub(super) fn prepare(
        &self,
        library: &Library<CustomLevel>,
        model: &LevelsModel,
    ) -> Result<NewPacks> {
        assert_background_thread();
        let levels = pack_levels(library, Kind::Finished)?;
        let wip = pack_levels(library, Kind::Wip)?;
        let mods = LEVEL_PACKS.all();

        // A repository is a list of packs, with dictionaries to find a pack or level by its ID. The
        // dictionaries are not updated when a pack gets other levels, so new levels need new ones.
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
        let mut ours = LevelsRepository::new()?;
        let mut all = LevelsRepository::new()?;

        // Copy the game's own packs from its repository to `all`. Skip ours, which are there from
        // the last time and may be outdated. The next loop adds the current ones.
        let shown = model.repository().as_nonnull().map(SafePtr::new);
        if let Some(shown) = &shown {
            let old_ours: Vec<_> = self.repository.packs().collect();
            for pack in shown.packs() {
                if !old_ours.contains(&pack) {
                    all.add_pack(pack)?;
                }
            }
        }

        // Add our two packs and those of mods to both new repositories.
        for repository in [&mut ours, &mut all] {
            // With the new levels. The packs themselves still have the old ones until `show`.
            repository.add_pack_with(self.levels.as_weak(), &levels)?;
            repository.add_pack_with(self.wip.as_weak(), &wip)?;
            for pack in &mods {
                repository.add_pack(pack.as_weak())?;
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
    pub(super) fn show(&self, new: &NewPacks, model: &LevelsModel) -> bool {
        assert_main_thread();
        self.levels.as_weak().set_levels(&new.levels);
        self.wip.as_weak().set_levels(&new.wip);
        self.repository.as_weak().replace_contents(&new.ours);

        let mut shown = model.repository();
        match &new.shown {
            Some(prepared) if prepared.as_gc() == shown => {
                shown.replace_contents(&new.all);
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

/// Which of SongCore's packs a level is in.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    /// In [`Packs::levels`].
    Finished,
    /// In [`Packs::wip`].
    Wip,
}

/// Everything that the game gets after a refresh. From [`Packs::prepare`], for [`Packs::show`].
pub(super) struct NewPacks {
    /// For [`Packs::levels`].
    levels: PackLevels,
    /// For [`Packs::wip`].
    wip: PackLevels,
    /// The new contents of [`Packs::repository`].
    ours: SafePtr<LevelsRepository>,
    /// The new contents of `shown`.
    all: SafePtr<LevelsRepository>,
    /// The game's repository, with every pack. `None` if it had none yet.
    shown: Option<SafePtr<LevelsRepository>>,
}

/// The levels in `library` of one kind. Slow with many levels.
fn pack_levels(library: &Library<CustomLevel>, kind: Kind) -> Result<PackLevels> {
    let levels = library.all().iter().filter(|level| level.wip == (kind == Kind::Wip));
    // The library keeps them alive.
    PackLevels::new(levels.map(|level| level.object.as_weak()).collect())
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
