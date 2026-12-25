//! The level packs that the menu shows, and the repository the game finds them in.

use anyhow::{Context, Result};
use bs_cordl::GlobalNamespace::{
    BeatmapLevel, BeatmapLevelPack, BeatmapLevelsModel, BeatmapLevelsRepository,
};
use bs_cordl::System::Collections::Generic::List_1;
use bs_cordl::System::DateTime;
use bs_cordl::UnityEngine::Random;
use quest_hook::libil2cpp::{
    Gc, Il2CppArray, Il2CppList, Il2CppString, NonNullGc, SafePtr, write_barrier,
};
use song_load_rs::library::Library;

use super::CustomLevel;
use crate::CUSTOM_PACK_PREFIX;
use crate::assets;
use crate::bridge::{
    sc_new_level_pack, sc_new_repository, sc_repository_add, sc_repository_clear,
    sc_repository_remove, sc_repository_update, sc_sprite_from_array,
};
use crate::registry::level_packs::LEVEL_PACKS;
use crate::utils::ExceptionText;

pub struct Packs {
    /// A `CustomLevelPack`, as is `wip`.
    levels: SafePtr<BeatmapLevelPack>,
    wip: SafePtr<BeatmapLevelPack>,
    /// A `CustomBeatmapLevelsRepository` with both, and those that mods register.
    pub repository: SafePtr<BeatmapLevelsRepository>,
}

impl Packs {
    /// Main thread, because it creates sprites.
    pub(super) fn new() -> Result<Self> {
        let cover = if has_evil_cover()? {
            assets::CUSTOM_LEVELS_COVER_EVIL
        } else {
            assets::CUSTOM_LEVELS_COVER
        };
        // SAFETY: this is the main thread.
        let repository = NonNullGc::new(unsafe { sc_new_repository() });
        Ok(Packs {
            levels: new_pack(&format!("{CUSTOM_PACK_PREFIX}CustomLevels"), "Custom Levels", cover)?,
            wip: new_pack(
                &format!("{CUSTOM_PACK_PREFIX}CustomWIPLevels"),
                "Custom WIP Levels",
                assets::CUSTOM_WIP_LEVELS_COVER,
            )?,
            repository: SafePtr::new(repository.context("the repository is null")?),
        })
    }

    /// Replaces the levels in the packs. Main thread, because the menu reads them.
    pub(super) fn set(&self, contents: &Contents) {
        contents.levels.put_in(&self.levels);
        contents.wip.put_in(&self.wip);
    }

    /// Replaces the packs that the game shows. Main thread.
    pub(super) fn publish(&self, model: &BeatmapLevelsModel) -> Result<()> {
        let shown = model._allLoadedBeatmapLevelsRepository;
        let shown = shown.as_nonnull().context("the game has no levels yet")?.as_gc();
        let ours = self.repository.as_gc();

        // SAFETY: the packs and repositories are live, and this is the main thread.
        unsafe {
            for pack in packs_in(ours) {
                sc_repository_remove(shown, pack);
            }
            sc_repository_clear(ours);
            sc_repository_add(ours, self.levels.as_gc());
            sc_repository_add(ours, self.wip.as_gc());
            for pack in LEVEL_PACKS.all() {
                sc_repository_add(ours, pack.as_gc());
            }
            sc_repository_update(ours);
            for pack in packs_in(ours) {
                sc_repository_add(shown, pack);
            }
            sc_repository_update(shown);
        }
        Ok(())
    }
}

/// The levels for both packs.
pub(super) struct Contents {
    levels: PackLevels,
    wip: PackLevels,
}

impl Contents {
    /// Sorts the levels, which is slow with many, so not for the main thread.
    pub fn new(library: &Library<CustomLevel>) -> Result<Self> {
        Ok(Contents {
            levels: PackLevels::new(library, false)?,
            wip: PackLevels::new(library, true)?,
        })
    }
}

/// Sorted by name, in the two collections that a pack has.
struct PackLevels {
    array: SafePtr<Il2CppArray<Gc<BeatmapLevel>>>,
    list: SafePtr<List_1<Gc<BeatmapLevel>>>,
}

impl PackLevels {
    fn new(library: &Library<CustomLevel>, wip: bool) -> Result<Self> {
        let levels = library.all().iter().filter(|level| level.wip == wip);
        // The library keeps them alive.
        let mut levels: Vec<Gc<BeatmapLevel>> = levels.map(|level| level.object.as_gc()).collect();
        // The game compares UTF-16, so this does too.
        levels.sort_by(|a, b| name(a).cmp(name(b)));

        let array = Il2CppArray::new(levels.iter().copied());
        let list = Il2CppList::<Gc<BeatmapLevel>>::from_items(levels.iter().copied());
        let list: Gc<List_1<Gc<BeatmapLevel>>> = list.cast()?;
        Ok(PackLevels {
            array: SafePtr::new(array.as_nonnull().context("the levels' array is null")?),
            list: SafePtr::new(list.as_nonnull().context("the levels' list is null")?),
        })
    }

    fn put_in(&self, pack: &SafePtr<BeatmapLevelPack>) {
        let mut pack = pack.as_weak();
        pack._beatmapLevels = self.array.as_gc();
        write_barrier(&mut pack._beatmapLevels);
        pack._allBeatmapLevels = self.list.as_gc();
        write_barrier(&mut pack._allBeatmapLevels);
    }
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

fn name(level: &Gc<BeatmapLevel>) -> &[u16] {
    let name = level.as_ref().and_then(|level| level.songName.as_ref());
    name.map_or(&[], Il2CppString::as_utf16)
}

/// The packs in `repository` when it was last updated.
fn packs_in(repository: Gc<BeatmapLevelsRepository>) -> Vec<Gc<BeatmapLevelPack>> {
    let packs = repository.as_ref().and_then(|r| r._beatmapLevelPacks.as_ref());
    packs.map_or_else(Vec::new, |packs| packs.as_slice().to_vec())
}
