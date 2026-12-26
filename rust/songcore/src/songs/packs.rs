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
use song_load_rs::Library;

use super::CustomLevel;
use super::repository::{ListedPack, new_repository, replace_contents};
use crate::CUSTOM_PACK_PREFIX;
use crate::assets;
use crate::bridge::{sc_new_level_pack, sc_sprite_from_array};
use crate::registry::level_packs::LEVEL_PACKS;
use crate::runtime::{assert_background_thread, assert_main_thread};
use crate::utils::ExceptionText;

pub struct Packs {
    /// A `CustomLevelPack`, as is `wip`.
    levels: SafePtr<BeatmapLevelPack>,
    wip: SafePtr<BeatmapLevelPack>,
    /// Has both, and those that mods register.
    pub repository: SafePtr<BeatmapLevelsRepository>,
}

impl Packs {
    /// Main thread.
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
            repository: SafePtr::new(new_repository(&[])?),
        })
    }

    /// The packs of the game and of mods. Any thread: their arrays are replaced and never changed,
    /// and [`Repositories::is_current`] tells later whether these were.
    pub(super) fn list(&self, model: &BeatmapLevelsModel) -> Result<OtherPacks> {
        let shown = model._allLoadedBeatmapLevelsRepository;
        let shown = shown.as_nonnull().context("the game has no levels yet")?;
        let shown = shown._beatmapLevelPacks.as_nonnull().context("the game has no packs")?;

        // Ours have those of mods too, as they were when we last published them.
        let ours = self.repository._beatmapLevelPacks.as_slice();
        let game = shown.as_slice().iter().filter(|pack| !ours.contains(pack));
        let game = game.filter_map(Gc::as_nonnull).map(SafePtr::new);
        Ok(OtherPacks {
            game: game.map(ListedPack::new).collect(),
            mods: LEVEL_PACKS.all().into_iter().map(ListedPack::new).collect(),
            shown: SafePtr::new(shown),
        })
    }

    /// Replaces the levels in our packs, and publishes them. Main thread, as `publish`.
    pub(super) fn set(&self, contents: &Contents, model: &BeatmapLevelsModel) -> Result<()> {
        contents.levels.put_in(&self.levels);
        contents.wip.put_in(&self.wip);
        match &contents.repositories {
            Some(new) if new.is_current(model) => {
                new.put_in(self, model);
                Ok(())
            }
            // The game's packs or those of mods changed meanwhile, which is rare.
            _ => self.publish(model),
        }
    }

    /// Shows the packs as they are now. Slow with many levels. Main thread, because the menu
    /// reads the repositories without a lock.
    pub(super) fn publish(&self, model: &BeatmapLevelsModel) -> Result<()> {
        let ours = [&self.levels, &self.wip].map(|pack| ListedPack::new(pack.clone()));
        Repositories::new(self.list(model)?, ours)?.put_in(self, model);
        Ok(())
    }
}

/// The packs that are not SongCore's own, at one moment.
pub(super) struct OtherPacks {
    game: Vec<ListedPack>,
    mods: Vec<ListedPack>,
    /// The game's array that `game` is from. Publishing replaces it, and so does the game when
    /// it loads its packs again.
    shown: SafePtr<Il2CppArray<Gc<BeatmapLevelPack>>>,
}

/// What a refresh gives to the menu, prepared so that the commit is short.
pub(super) struct Contents {
    levels: PackLevels,
    wip: PackLevels,
    /// `None` if the game had no packs yet.
    repositories: Option<Repositories>,
}

impl Contents {
    /// Slow with many levels, so not for the main thread.
    pub fn new(
        library: &Library<CustomLevel>,
        packs: &Packs,
        others: Option<OtherPacks>,
    ) -> Result<Self> {
        let levels = PackLevels::new(library, false)?;
        let wip = PackLevels::new(library, true)?;
        // The packs get these levels only in the commit.
        let ours = [(&packs.levels, &levels), (&packs.wip, &wip)]
            .map(|(pack, new)| ListedPack { pack: pack.clone(), levels: Some(new.array.clone()) });
        let repositories = others.map(|others| Repositories::new(others, ours)).transpose()?;
        Ok(Contents { levels, wip, repositories })
    }
}

/// The new contents of both repositories.
struct Repositories {
    /// For [`Packs::repository`].
    ours: SafePtr<BeatmapLevelsRepository>,
    /// For the game's, which has every pack.
    all: SafePtr<BeatmapLevelsRepository>,
    /// See [`OtherPacks::shown`].
    replaces: SafePtr<Il2CppArray<Gc<BeatmapLevelPack>>>,
}

impl Repositories {
    fn new(others: OtherPacks, ours: [ListedPack; 2]) -> Result<Self> {
        let OtherPacks { game, mods, shown } = others;
        let ours = [&ours[..], &mods].concat();
        let all = [&game[..], &ours].concat();
        Ok(Repositories {
            ours: SafePtr::new(new_repository(&ours)?),
            all: SafePtr::new(new_repository(&all)?),
            replaces: shown,
        })
    }

    /// Whether nothing else was published since the packs were listed.
    fn is_current(&self, model: &BeatmapLevelsModel) -> bool {
        let shown = model._allLoadedBeatmapLevelsRepository;
        shown.as_ref().is_some_and(|shown| shown._beatmapLevelPacks == self.replaces.as_gc())
    }

    /// Main thread, see [`replace_contents`].
    fn put_in(&self, packs: &Packs, model: &BeatmapLevelsModel) {
        let mut shown = model._allLoadedBeatmapLevelsRepository;
        if let Some(shown) = shown.as_mut() {
            replace_contents(&mut packs.repository.as_weak(), &self.ours);
            replace_contents(shown, &self.all);
        }
    }
}

/// Sorted by name, in the two collections that a pack has.
struct PackLevels {
    array: SafePtr<Il2CppArray<Gc<BeatmapLevel>>>,
    list: SafePtr<List_1<Gc<BeatmapLevel>>>,
}

impl PackLevels {
    /// Those that are WIP, or those that are not.
    fn new(library: &Library<CustomLevel>, wip: bool) -> Result<Self> {
        // Sorting many levels there would drop frames.
        assert_background_thread();
        let levels = library.all().iter().filter(|level| level.wip == wip);
        // The library keeps them alive.
        let mut levels: Vec<_> = levels.map(|level| level.object.as_weak()).collect();
        // The game compares UTF-16, so this does too.
        levels.sort_by(|a, b| {
            let [a, b] = [a, b].map(|level| level.songName.as_ref().map(Il2CppString::as_utf16));
            a.cmp(&b)
        });

        let array = Il2CppArray::new(levels.iter().map(NonNullGc::as_gc));
        let list = Il2CppList::<Gc<BeatmapLevel>>::from_items(levels.iter().map(NonNullGc::as_gc));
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
    // Unity's `Random` only works there.
    assert_main_thread();
    let mut now = DateTime::get_Now().exception_text()?;
    let month = now.get_Month().exception_text()?;
    let day = now.get_Day().exception_text()?;
    let chance = Random::Range_i32_i32_1(0, 20).exception_text()?;
    Ok((month, day) == (4, 1) || chance == 0)
}

/// An empty pack, with `cover` as an image file. Main thread.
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
