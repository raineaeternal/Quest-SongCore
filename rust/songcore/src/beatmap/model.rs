//! Where the game keeps its level packs.

use bs_cordl::GlobalNamespace::BeatmapLevelsModel;
use quest_hook::libil2cpp::{Gc, NonNullGc};

use super::LevelsRepository;

game_class! {
    /// The game's service for levels. It loads the packs, and finds levels and their files by ID.
    /// Zenject has one for each run of the game.
    ///
    /// SongCore uses it to get at the [`LevelsRepository`] that the menu shows, and adds the custom
    /// packs to that.
    LevelsModel => BeatmapLevelsModel, "BeatmapLevelsModel"
}

impl LevelsModel {
    /// The repository with every pack that the menu shows. Null until the game has loaded its packs.
    /// It makes another one each time that it does.
    pub fn repository(&self) -> Gc<LevelsRepository> {
        LevelsRepository::of(self._allLoadedBeatmapLevelsRepository)
    }

    /// Makes the game use `repository` from now on. Whoever has the old one does not notice, so this
    /// is only for right after the game has loaded its packs, see `hooks/levels_repository.rs`.
    /// After that, use [`LevelsRepository::replace_contents`].
    pub fn set_repository(&mut self, repository: NonNullGc<LevelsRepository>) {
        set_field!(self.object._allLoadedBeatmapLevelsRepository = repository.as_gc().type_cast());
    }
}
