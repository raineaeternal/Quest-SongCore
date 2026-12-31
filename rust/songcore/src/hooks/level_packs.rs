//! Hides the download icon on SongCore's own level packs.

use bs_cordl::GlobalNamespace::{AnnotatedBeatmapLevelCollectionCell, IEntitlementModel};
use log::error;
use quest_hook::hook;
use quest_hook::libil2cpp::Gc;

use crate::beatmap::LevelPack;

pub fn install() {
    install!(refresh_availability,);
}

#[hook("", "AnnotatedBeatmapLevelCollectionCell", "RefreshAvailabilityAsync")]
fn refresh_availability(
    this: &mut AnnotatedBeatmapLevelCollectionCell,
    entitlement_model: Gc<IEntitlementModel>,
) {
    refresh_availability.original(this, entitlement_model);

    let pack = LevelPack::of(this._beatmapLevelPack);
    if pack.as_ref().is_some_and(LevelPack::is_custom)
        && let Err(error) = this.SetDownloadIconVisible(false)
    {
        error!("SetDownloadIconVisible failed: {error:?}");
    }
}
