//! Hides the download icon on SongCore's own level packs.

use bs_cordl::GlobalNamespace::{
    AnnotatedBeatmapLevelCollectionCell, BeatmapLevelPack, IEntitlementModel,
};
use log::error;
use quest_hook::hook;
use quest_hook::libil2cpp::Gc;
use songcore_core::CUSTOM_LEVEL_PACK_PREFIX;

use crate::hooks::custom_id;

pub fn install() {
    install!(refresh_availability,);
}

/// Whether `pack` is one of SongCore's. They are plain `BeatmapLevelPack`s, so
/// their ID tells them apart.
fn is_custom_level_pack(pack: Gc<BeatmapLevelPack>) -> bool {
    pack.as_ref()
        .is_some_and(|pack| custom_id(pack.packID, CUSTOM_LEVEL_PACK_PREFIX))
}

#[hook("", "AnnotatedBeatmapLevelCollectionCell", "RefreshAvailabilityAsync")]
fn refresh_availability(
    this: &mut AnnotatedBeatmapLevelCollectionCell,
    entitlement_model: Gc<IEntitlementModel>,
) {
    refresh_availability.original(this, entitlement_model);

    if is_custom_level_pack(this._beatmapLevelPack)
        && let Err(error) = this.SetDownloadIconVisible(false)
    {
        error!("SetDownloadIconVisible failed: {error:?}");
    }
}
