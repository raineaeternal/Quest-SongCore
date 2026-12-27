//! Gives the game a separate repository for the levels it shows, so that adding packs
//! to it does not change the game's other repositories.

use anyhow::{Context, Result};
use bs_cordl::GlobalNamespace::BeatmapLevelsModel;
use log::error;
use quest_hook::hook;
use quest_hook::libil2cpp::Gc;

use crate::beatmap::{LevelsModel, LevelsRepository};

pub fn install() {
    install!(load_all_level_packs);
}

#[hook("", "BeatmapLevelsModel", "LoadAllBeatmapLevelPacks")]
fn load_all_level_packs(this: &mut BeatmapLevelsModel) {
    load_all_level_packs.original(this);

    if let Err(error) = replace_repository(LevelsModel::of(this.into())) {
        error!("Cannot replace the game's levels repository: {error:#}");
    }

    // TODO: Add our packs again here. The new repository has only the game's packs. A refresh
    // that is running notices that in `Packs::show`, but if none is, our packs stay missing until
    // the next one that changes something. Calling `SongLoader::update_packs` would fix it, but
    // needs an affinity hook to get the loader.
}

fn replace_repository(mut model: Gc<LevelsModel>) -> Result<()> {
    let shown = model.repository();
    let shown = shown.as_ref().context("the game made none")?;
    let mut new = LevelsRepository::new()?;
    for pack in shown.packs() {
        new.add_pack(pack)?;
    }
    model.set_repository(new);
    Ok(())
}
