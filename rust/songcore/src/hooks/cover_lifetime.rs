//! Releases a level bar's cover request when its level changes or it dies.

use bs_cordl::GlobalNamespace::LevelBar;
use log::error;
use quest_hook::hook;
use quest_hook::libil2cpp::Gc;

pub fn install() {
    install!(level_bar_on_destroy,);
}

/// SetupData releases earlier covers; OnDestroy must release the final request.
#[hook("", "LevelBar", "OnDestroy")]
fn level_bar_on_destroy(this: &mut LevelBar) {
    level_bar_on_destroy.original(this);

    let level = std::mem::replace(&mut this._beatmapLevel, Gc::null());
    let Some(level) = level.as_ref() else {
        return;
    };
    let mut media = level.previewMediaData;

    if media.is_null() {
        return;
    }

    if let Err(error) = media.UnloadCoverSprite() {
        error!("UnloadCoverSprite threw: {error:?}");
    }
}
