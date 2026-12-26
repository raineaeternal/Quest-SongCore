//! The game's collection of level packs, which finds packs and levels by ID.
//!
//! These fill the game's class directly, because its constructor may not accept a level that is in
//! two packs.

use anyhow::{Context, Result};
use bs_cordl::GlobalNamespace::{BeatmapLevel, BeatmapLevelPack, BeatmapLevelsRepository};
use log::warn;
use quest_hook::libil2cpp::{Gc, Il2CppArray, Il2CppList, NonNullGc};

use crate::runtime::assert_main_thread;
use crate::utils::ExceptionText;

/// A repository without packs, for [`add_pack`].
pub fn new_repository() -> Result<NonNullGc<BeatmapLevelsRepository>> {
    let none = Il2CppList::<Gc<BeatmapLevelPack>>::from_items([]);
    let repository = BeatmapLevelsRepository::New(none.cast()?).exception_text()?;
    let mut repository = repository.as_nonnull().context("the repository is null")?;
    // Never null, whatever the constructor does with an empty list.
    set_field!(repository._beatmapLevelPacks = Il2CppArray::new([]));
    Ok(repository)
}

/// Adds `pack` with `levels`, which it may not have yet. Of packs or levels with the same ID, the
/// first one counts. Slow with many levels.
pub fn add_pack(
    repository: &mut BeatmapLevelsRepository,
    pack: NonNullGc<BeatmapLevelPack>,
    levels: NonNullGc<Il2CppArray<Gc<BeatmapLevel>>>,
) -> Result<()> {
    let mut packs_by_id = repository._idToBeatmapLevelPack;
    if !packs_by_id.TryAdd(pack.packID, pack.as_gc()).exception_text()? {
        warn!("There is already a level pack with the ID {}", pack.packID.to_string_lossy());
        return Ok(());
    }
    // An array cannot grow. There are few packs, so copying it is fast.
    let packs = [repository._beatmapLevelPacks.as_slice(), &[pack.as_gc()]].concat();
    set_field!(repository._beatmapLevelPacks = Il2CppArray::new(packs));

    let mut levels_by_id = repository._idToBeatmapLevel;
    let mut pack_ids_by_level = repository._beatmapLevelIdToBeatmapLevelPackId;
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

/// Gives `repository` the contents of `new`, so that whoever has it sees them too. Only replaces
/// four references. Main thread, because the menu reads it without a lock.
pub fn replace_contents(repository: &mut BeatmapLevelsRepository, new: &BeatmapLevelsRepository) {
    // The menu would see some of the old contents with some of the new.
    assert_main_thread();
    set_field!(repository._beatmapLevelPacks = new._beatmapLevelPacks);
    set_field!(repository._idToBeatmapLevelPack = new._idToBeatmapLevelPack);
    set_field!(repository._idToBeatmapLevel = new._idToBeatmapLevel);
    set_field!(
        repository._beatmapLevelIdToBeatmapLevelPackId = new._beatmapLevelIdToBeatmapLevelPackId
    );
}
