//! Gives the game a separate repository for the levels it shows, so that adding packs
//! to it does not change the game's other repositories.

use anyhow::{Context, Result};
use bs_cordl::GlobalNamespace::BeatmapLevelsModel;
use log::error;
use quest_hook::hook;

use crate::songs::repository::{add_pack, new_repository};

pub fn install() {
    install!(load_all_level_packs);
}

#[hook("", "BeatmapLevelsModel", "LoadAllBeatmapLevelPacks")]
fn load_all_level_packs(this: &mut BeatmapLevelsModel) {
    load_all_level_packs.original(this);

    if let Err(error) = replace_repository(this) {
        error!("Cannot replace the game's levels repository: {error:#}");
    }

    // TODO: Add our packs again here. The new repository has only the game's packs. A refresh
    // that is running notices that in `Packs::show`, but if none is, our packs stay missing until
    // the next one that changes something. Calling `SongLoader::update_packs` would fix it, but
    // needs an affinity hook to get the loader.
}

fn replace_repository(model: &mut BeatmapLevelsModel) -> Result<()> {
    let shown = model._allLoadedBeatmapLevelsRepository;
    let shown = shown.as_ref().context("the game made none")?;
    let mut new = new_repository()?;
    for pack in shown._beatmapLevelPacks.as_slice() {
        if let Some(pack) = pack.as_nonnull()
            && let Some(levels) = pack._beatmapLevels.as_nonnull()
        {
            add_pack(&mut new, pack, levels)?;
        }
    }
    set_field!(model._allLoadedBeatmapLevelsRepository = new.as_gc());
    Ok(())
}
