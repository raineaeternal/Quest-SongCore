//! The level packs that the menu shows, and the repository the game finds them in.

use anyhow::{Context, Result};
use bs_cordl::GlobalNamespace::{
    BeatmapLevel, BeatmapLevelPack, BeatmapLevelsModel, BeatmapLevelsRepository,
};
use bs_cordl::System::DateTime;
use bs_cordl::UnityEngine::Random;
use quest_hook::libil2cpp::{
    Gc, Il2CppArray, Il2CppList, Il2CppString, NonNullGc, SafePtr, write_barrier,
};

use super::Located;
use super::events::{CUSTOM_LEVEL_PACKS_REFRESHED, CUSTOM_LEVEL_PACKS_WILL_REFRESH, Repository};
use crate::assets;
use crate::bridge::{
    sc_new_level_pack, sc_new_repository, sc_repository_add, sc_repository_clear,
    sc_repository_remove, sc_repository_update, sc_sprite_from_array,
};
use crate::utils::ExceptionText;

#[derive(Clone)]
pub struct Packs {
    /// A `CustomLevelPack`, as is `wip`.
    pub levels: SafePtr<BeatmapLevelPack>,
    pub wip: SafePtr<BeatmapLevelPack>,
    /// A `CustomBeatmapLevelsRepository` with both, and those that mods add.
    pub repository: SafePtr<BeatmapLevelsRepository>,
}

/// On April 1st, and otherwise one time in 20.
fn has_evil_cover() -> Result<bool> {
    let mut now = DateTime::get_Now().exception_text()?;
    let month = now.get_Month().exception_text()?;
    let day = now.get_Day().exception_text()?;
    let chance = Random::Range_i32_i32_1(0, 20).exception_text()?;
    Ok((month, day) == (4, 1) || chance == 0)
}

fn new_pack(id: &str, name: &str, cover: &[u8]) -> Result<SafePtr<BeatmapLevelPack>> {
    // SAFETY: `cover` is readable, and the strings and the sprite are live.
    let pack = unsafe {
        let cover = sc_sprite_from_array(cover.as_ptr(), cover.len());
        sc_new_level_pack(Il2CppString::new(id), Il2CppString::new(name), cover)
    };
    let pack = NonNullGc::new(pack).with_context(|| format!("the pack '{name}' is null"))?;
    Ok(SafePtr::new(pack))
}

/// Sorted by name. The game compares UTF-16, so this does too.
fn set_levels<'a>(
    pack: &SafePtr<BeatmapLevelPack>,
    levels: impl Iterator<Item = &'a Located>,
) -> Result<()> {
    let mut levels: Vec<Gc<BeatmapLevel>> =
        levels.map(|(_, level)| level.object.object.as_gc()).collect();
    levels.sort_by(|a, b| name(a).cmp(name(b)));

    let mut pack = pack.as_weak();
    pack._beatmapLevels = Il2CppArray::new(levels.iter().copied());
    write_barrier(&mut pack._beatmapLevels);
    let additional = pack._additionalBeatmapLevels;
    let additional = additional.as_ref().map_or(&[][..], |list| {
        &list._items.as_slice()[..list._size as usize]
    });
    let all = Il2CppList::<Gc<BeatmapLevel>>::from_items(levels.iter().chain(additional).copied());
    pack._allBeatmapLevels = all.cast()?;
    write_barrier(&mut pack._allBeatmapLevels);
    Ok(())
}

fn name(level: &Gc<BeatmapLevel>) -> &[u16] {
    let name = level.as_ref().and_then(|level| level.songName.as_ref());
    name.map_or(&[], Il2CppString::as_utf16)
}

/// The packs in `repository` when it was last updated.
fn packs_in(repository: Gc<BeatmapLevelsRepository>) -> Vec<Gc<BeatmapLevelPack>> {
    let packs = repository.as_ref().and_then(|r| r._beatmapLevelPacks.as_ref());
    packs.map_or_else(Vec::new, |packs| packs.as_slice().to_vec())
}

impl Packs {
    /// Main thread, because it creates sprites.
    pub(super) fn new() -> Result<Self> {
        let cover = if has_evil_cover()? {
            assets::CUSTOM_LEVELS_COVER_EVIL
        } else {
            assets::CUSTOM_LEVELS_COVER
        };
        let repository = NonNullGc::new(unsafe { sc_new_repository() });
        Ok(Packs {
            levels: new_pack("custom_levelPack_CustomLevels", "Custom Levels", cover)?,
            wip: new_pack(
                "custom_levelPack_CustomWIPLevels",
                "Custom WIP Levels",
                assets::CUSTOM_WIP_LEVELS_COVER,
            )?,
            repository: SafePtr::new(repository.context("the repository is null")?),
        })
    }

    /// Replaces the levels in the packs. Slow with many levels, so not for the
    /// main thread.
    pub(super) fn fill(&self, levels: &[Located]) -> Result<()> {
        set_levels(&self.levels, levels.iter().filter(|(_, level)| !level.wip))?;
        set_levels(&self.wip, levels.iter().filter(|(_, level)| level.wip))
    }

    /// Replaces the packs that the game shows, and runs the pack events. Main
    /// thread.
    pub(super) fn publish(&self, model: &BeatmapLevelsModel) -> Result<()> {
        let shown = model._allLoadedBeatmapLevelsRepository;
        let shown = shown.as_nonnull().context("the game has no levels yet")?.as_gc();
        let ours = self.repository.as_gc();

        // SAFETY, here and below: the packs and repositories are live, and this is
        // the main thread.
        unsafe {
            for pack in packs_in(ours) {
                sc_repository_remove(shown, pack);
            }
            sc_repository_clear(ours);
            sc_repository_add(ours, self.levels.as_gc());
            sc_repository_add(ours, self.wip.as_gc());
        }
        // Mods add their packs here.
        CUSTOM_LEVEL_PACKS_WILL_REFRESH.invoke(&Repository(ours));
        unsafe {
            sc_repository_update(ours);
            for pack in packs_in(ours) {
                sc_repository_add(shown, pack);
            }
            sc_repository_update(shown);
        }
        CUSTOM_LEVEL_PACKS_REFRESHED.invoke(&Repository(ours));
        Ok(())
    }
}
