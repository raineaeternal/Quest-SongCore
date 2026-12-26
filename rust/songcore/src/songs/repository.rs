//! The game's collection of level packs, which finds packs and levels by ID.

use anyhow::{Context, Result};
use bs_cordl::GlobalNamespace::{BeatmapLevel, BeatmapLevelPack, BeatmapLevelsRepository};
use log::warn;
use quest_hook::libil2cpp::{Gc, Il2CppArray, Il2CppList, NonNullGc, SafePtr, write_barrier};

use crate::runtime::assert_main_thread;
use crate::utils::ExceptionText;

/// A pack for a repository, and the levels to find in it. Can go to another thread.
#[derive(Clone)]
pub struct ListedPack {
    pub pack: SafePtr<BeatmapLevelPack>,
    /// Not always those that the pack has now. `None` if it has no array.
    pub levels: Option<SafePtr<Il2CppArray<Gc<BeatmapLevel>>>>,
}

impl ListedPack {
    /// With the levels that it has now.
    pub fn new(pack: SafePtr<BeatmapLevelPack>) -> Self {
        let levels = pack._beatmapLevels.as_nonnull().map(SafePtr::new);
        ListedPack { pack, levels }
    }
}

/// A repository with `packs`. Of packs or levels with the same ID, it has the first one.
/// Slow with many levels.
pub fn new_repository(packs: &[ListedPack]) -> Result<NonNullGc<BeatmapLevelsRepository>> {
    // Not filled by the constructor, which may not accept levels that are in two packs.
    let none = Il2CppList::<Gc<BeatmapLevelPack>>::from_items([]);
    let repository = BeatmapLevelsRepository::New(none.cast()?).exception_text()?;
    let mut repository = repository.as_nonnull().context("the repository is null")?;
    let mut packs_by_id = repository._idToBeatmapLevelPack;
    let mut levels_by_id = repository._idToBeatmapLevel;
    let mut pack_ids_by_level = repository._beatmapLevelIdToBeatmapLevelPackId;

    let mut added = Vec::with_capacity(packs.len());
    for ListedPack { pack, levels } in packs {
        if !packs_by_id.TryAdd(pack.packID, pack.as_gc()).exception_text()? {
            warn!("There is already a level pack with the ID {}", pack.packID.to_string_lossy());
            continue;
        }
        added.push(pack);

        for &object in levels.as_ref().map_or(&[][..], |levels| levels.as_slice()) {
            let Some(level) = object.as_ref() else {
                continue;
            };
            levels_by_id.TryAdd(level.levelID, object).exception_text()?;
            pack_ids_by_level.TryAdd(level.levelID, pack.packID).exception_text()?;
        }
    }
    repository._beatmapLevelPacks = Il2CppArray::new(added.into_iter().map(SafePtr::as_gc));
    write_barrier(&mut repository._beatmapLevelPacks);
    Ok(repository)
}

/// Gives `repository` the contents of `new`, so that whoever has it sees them too. Main
/// thread, because the menu reads it without a lock.
pub fn replace_contents(repository: &mut BeatmapLevelsRepository, new: &BeatmapLevelsRepository) {
    // The menu would see some of the old contents with some of the new.
    assert_main_thread();
    repository._beatmapLevelPacks = new._beatmapLevelPacks;
    write_barrier(&mut repository._beatmapLevelPacks);
    repository._idToBeatmapLevelPack = new._idToBeatmapLevelPack;
    write_barrier(&mut repository._idToBeatmapLevelPack);
    repository._idToBeatmapLevel = new._idToBeatmapLevel;
    write_barrier(&mut repository._idToBeatmapLevel);
    repository._beatmapLevelIdToBeatmapLevelPackId = new._beatmapLevelIdToBeatmapLevelPackId;
    write_barrier(&mut repository._beatmapLevelIdToBeatmapLevelPackId);
}
