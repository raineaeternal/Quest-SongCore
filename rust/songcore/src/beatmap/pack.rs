//! One cover in the menu, with the songs behind it.

use anyhow::{Context, Result};
use bs_cordl::GlobalNamespace::{BeatmapLevel, BeatmapLevelPack};
use bs_cordl::System::Collections::Generic::List_1;
use quest_hook::libil2cpp::{
    Gc, Il2CppArray, Il2CppClass, Il2CppList, Il2CppString, NonNullGc, SafePtr,
};

use super::GameLevel;
use crate::bridge::{sc_new_level_pack, sc_sprite_from_array};
use crate::runtime::{assert_background_thread, assert_main_thread};

game_class! {
    /// A level pack: an ID, a name, a cover and levels. It may be one of the game's, of a mod or of
    /// SongCore.
    ///
    /// SongCore has two, "Custom Levels" and "Custom WIP Levels", in
    /// [`Packs`](crate::songs::SongLoader::packs). They stay the same objects while the game runs, and
    /// only get other levels. Mods add theirs to
    /// [`LEVEL_PACKS`](crate::registry::level_packs::LEVEL_PACKS).
    LevelPack => BeatmapLevelPack, "BeatmapLevelPack"
}

impl LevelPack {
    /// A `CustomLevelPack` without levels. `cover` is the contents of an image file. Main thread.
    pub fn new(id: &str, name: &str, cover: &[u8]) -> Result<NonNullGc<Self>> {
        // Unity only makes sprites there.
        assert_main_thread();
        // SAFETY: `cover` is readable, and the strings and the sprite are live.
        let pack = unsafe {
            let cover = sc_sprite_from_array(cover.as_ptr(), cover.len());
            sc_new_level_pack(Il2CppString::new(id), Il2CppString::new(name), cover)
        };
        Self::of(pack).as_nonnull().with_context(|| format!("the pack '{name}' is null"))
    }

    /// Whether it is a `SongCore::SongLoader::CustomLevelPack`, which needs no download icon. Mods
    /// can make those too.
    pub fn is_custom(&self) -> bool {
        // custom-types registers its classes under the stringified C++ namespace.
        Il2CppClass::find("SongCore::SongLoader", "CustomLevelPack")
            .is_some_and(|custom| custom.is_assignable_from(self.class()))
    }

    /// Replaces its levels. A repository does not notice, see
    /// [`LevelsRepository`](super::LevelsRepository). Main thread, because the menu reads
    /// them without a lock.
    pub fn set_levels(&mut self, levels: &PackLevels) {
        // The menu would see one collection with the old levels and one with the new.
        assert_main_thread();
        set_field!(self.object._beatmapLevels = levels.array.as_gc());
        set_field!(self.object._allBeatmapLevels = levels.list.as_gc());
    }
}

/// New levels for one [`LevelPack`], sorted by name. A pack has the same levels in two collections,
/// and this has both.
///
/// Sorting is slow and the pack may only change on the main thread, so a refresh makes this in the
/// background and then gives it to [`LevelPack::set_levels`], which is fast.
pub struct PackLevels {
    /// For `_beatmapLevels`.
    pub(super) array: SafePtr<Il2CppArray<Gc<BeatmapLevel>>>,
    /// For `_allBeatmapLevels`.
    list: SafePtr<List_1<Gc<BeatmapLevel>>>,
}

impl PackLevels {
    /// Sorts `levels`, which something else keeps alive until this returns. Slow with many levels.
    pub fn new(mut levels: Vec<NonNullGc<GameLevel>>) -> Result<Self> {
        // Sorting many levels there would drop frames.
        assert_background_thread();
        // The game compares UTF-16, so this does too.
        levels.sort_by(|a, b| a.songName.as_utf16().cmp(b.songName.as_utf16()));

        let levels = levels.iter().map(|level| level.as_gc().type_cast::<BeatmapLevel>());
        let array = Il2CppArray::new(levels.clone());
        let list = Il2CppList::<Gc<BeatmapLevel>>::from_items(levels);
        let list: Gc<List_1<Gc<BeatmapLevel>>> = list.cast()?;
        Ok(PackLevels {
            array: array.into_safe_ptr(),
            list: list.into_safe_ptr(),
        })
    }
}
