//! The game's collection of level packs.

use anyhow::{Context, Result};
use bs_cordl::GlobalNamespace::{BeatmapLevel, BeatmapLevelPack, BeatmapLevelsRepository};
use log::warn;
use quest_hook::libil2cpp::{Gc, Il2CppArray, Il2CppList, NonNullGc};

use super::{LevelPack, PackLevels};
use crate::runtime::assert_main_thread;
use crate::utils::ExceptionText;

game_class! {
    /// A list of level packs, with dictionaries to find packs and levels by ID.
    ///
    /// There are two repositories:
    ///
    /// - The game's repository has all packs: the game's, SongCore's and those of mods. The menu
    ///   shows it. Get it with [`LevelsModel::repository`](super::LevelsModel::repository).
    /// - SongCore's repository has only SongCore's packs and those of mods. The game gets it when it
    ///   reloads the custom levels. It is in [`SongLoader::packs`](crate::songs::SongLoader::packs).
    ///
    /// # Changing the levels
    ///
    /// [`Self::add_pack`] copies the pack's levels into the dictionaries. If the pack's levels change
    /// after that, the dictionaries are wrong: they miss the new levels and still have the removed
    /// ones. To correct them, a refresh does this for both repositories:
    ///
    /// 1. In the background, make a new repository and add every pack to it.
    /// 2. On the main thread, call [`Self::replace_contents`] to move the new contents into the
    ///    existing repository. This is fast, and the menu never sees a half-filled repository.
    ///
    /// # Why not the game's constructor
    ///
    /// The game's constructor can fill the dictionaries too, but it may fail if two packs have the
    /// same level. [`Self::add_pack`] keeps the first one instead.
    LevelsRepository => BeatmapLevelsRepository, "BeatmapLevelsRepository"
}

impl LevelsRepository {
    /// Without packs. Add them with [`Self::add_pack`].
    pub fn new() -> Result<NonNullGc<Self>> {
        let none = Il2CppList::<Gc<BeatmapLevelPack>>::from_items([]);
        let repository = BeatmapLevelsRepository::New(none.cast()?).exception_text()?;
        let mut repository = Self::of(repository).as_nonnull().context("the repository is null")?;
        // Never null, whatever the constructor does with an empty list.
        set_field!(repository.object._beatmapLevelPacks = Il2CppArray::new([]));
        Ok(repository)
    }

    /// In the order that the menu shows them.
    pub fn packs(&self) -> impl Iterator<Item = NonNullGc<LevelPack>> {
        let packs = self._beatmapLevelPacks.as_slice().iter();
        packs.filter_map(|&pack| LevelPack::of(pack).as_nonnull())
    }

    /// Adds `pack` with the levels it has. Skips a pack that has no array of levels, not even an
    /// empty one. Of packs or levels with the same ID, the first one counts. Slow with many levels.
    pub fn add_pack(&mut self, pack: NonNullGc<LevelPack>) -> Result<()> {
        match pack._beatmapLevels.as_nonnull() {
            Some(levels) => self.add(pack, levels),
            None => Ok(()),
        }
    }

    /// As [`Self::add_pack`], with the levels that `pack` will get later. For SongCore's own packs,
    /// which keep their old levels until the new ones are shown.
    pub fn add_pack_with(&mut self, pack: NonNullGc<LevelPack>, levels: &PackLevels) -> Result<()> {
        self.add(pack, levels.array.as_weak())
    }

    /// Adds `pack` to the list, and `pack` and `levels` to the dictionaries.
    fn add(
        &mut self,
        pack: NonNullGc<LevelPack>,
        levels: NonNullGc<Il2CppArray<Gc<BeatmapLevel>>>,
    ) -> Result<()> {
        let game_pack: Gc<BeatmapLevelPack> = pack.as_gc().type_cast();
        let mut packs_by_id = self._idToBeatmapLevelPack;
        if !packs_by_id.TryAdd(pack.packID, game_pack).exception_text()? {
            warn!("There is already a level pack with the ID {}", pack.packID.to_string_lossy());
            return Ok(());
        }
        // An array cannot grow. There are few packs, so copying it is fast.
        let packs = [self._beatmapLevelPacks.as_slice(), &[game_pack]].concat();
        set_field!(self.object._beatmapLevelPacks = Il2CppArray::new(packs));

        let mut levels_by_id = self._idToBeatmapLevel;
        let mut pack_ids_by_level = self._beatmapLevelIdToBeatmapLevelPackId;
        for level in levels.as_slice() {
            // Mods fill the arrays of their packs.
            let Some(level) = level.as_nonnull() else {
                continue;
            };
            levels_by_id.TryAdd(level.levelID, level.as_gc()).exception_text()?;
            pack_ids_by_level.TryAdd(level.levelID, pack.packID).exception_text()?;
        }
        Ok(())
    }

    /// Takes over the contents of `new`, so that whoever has this one sees them too. Only replaces
    /// four references. Main thread, because the menu reads it without a lock.
    pub fn replace_contents(&mut self, new: &Self) {
        // The menu would see some of the old contents with some of the new.
        assert_main_thread();
        set_field!(self.object._beatmapLevelPacks = new._beatmapLevelPacks);
        set_field!(self.object._idToBeatmapLevelPack = new._idToBeatmapLevelPack);
        set_field!(self.object._idToBeatmapLevel = new._idToBeatmapLevel);
        set_field!(
            self.object._beatmapLevelIdToBeatmapLevelPackId =
                new._beatmapLevelIdToBeatmapLevelPackId
        );
    }
}
