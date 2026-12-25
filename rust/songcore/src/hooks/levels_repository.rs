//! Gives the game a separate repository for the levels it shows, so that adding packs
//! to it does not change the game's other repositories.

use anyhow::{Context, Result};
use bs_cordl::GlobalNamespace::BeatmapLevelsModel;
use log::error;
use quest_hook::hook;
use quest_hook::libil2cpp::{Gc, SafePtr, write_barrier};

use crate::songs::repository::{ListedPack, new_repository};

pub fn install() {
    install!(load_all_level_packs);
}

#[hook("", "BeatmapLevelsModel", "LoadAllBeatmapLevelPacks")]
fn load_all_level_packs(this: &mut BeatmapLevelsModel) {
    load_all_level_packs.original(this);

    if let Err(error) = replace_repository(this) {
        error!("Cannot replace the game's levels repository: {error:#}");
    }
}

fn replace_repository(model: &mut BeatmapLevelsModel) -> Result<()> {
    let shown = model._allLoadedBeatmapLevelsRepository;
    let shown = shown.as_ref().context("the game made none")?;
    let packs = shown._beatmapLevelPacks.as_slice().iter();
    let packs = packs.filter_map(Gc::as_nonnull).map(SafePtr::new);
    let packs: Vec<_> = packs.map(ListedPack::new).collect();
    model._allLoadedBeatmapLevelsRepository = new_repository(&packs)?.as_gc();
    write_barrier(&mut model._allLoadedBeatmapLevelsRepository);
    Ok(())
}
