//! Hides the download icon on SongCore's own level packs.

use bs_cordl::GlobalNamespace::{
    AnnotatedBeatmapLevelCollectionCell, BeatmapLevelPack, IEntitlementModel,
};
use log::error;
use quest_hook::hook;
use quest_hook::libil2cpp::{Gc, Il2CppClass};

pub fn install() {
    install!(refresh_availability,);
}

/// Whether `pack` is a `SongCore::SongLoader::CustomLevelPack`.
fn is_custom_level_pack(pack: Gc<BeatmapLevelPack>) -> bool {
    let Some(pack) = pack.as_ref() else {
        return false;
    };
    // custom-types registers its classes under the stringified C++ namespace.
    Il2CppClass::find("SongCore::SongLoader", "CustomLevelPack")
        .is_some_and(|level_pack| level_pack.is_assignable_from(pack.class()))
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
