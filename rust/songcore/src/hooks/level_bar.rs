//! Releases a level bar's cover request when it dies.

use bs_cordl::GlobalNamespace::LevelBar;
use log::error;
use quest_hook::hook;
use quest_hook::libil2cpp::{Gc, Il2CppClass, Il2CppObject};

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
    let media = Gc::<Il2CppObject>::new(media.get_pointer_mut().cast());
    if let Some(media) = Option::<&mut Il2CppObject>::from(media) {
        unload_cover_sprite(media);
    }
}

/// Calls `IPreviewMediaData.UnloadCoverSprite` on `media`. It goes through the
/// interface's vtable slot, so an explicit implementation is found too.
fn unload_cover_sprite(media: &mut Il2CppObject) {
    let implementation = Il2CppClass::find("", "IPreviewMediaData").and_then(|interface| {
        let declared = interface
            .methods()
            .iter()
            .find(|method| method.name() == "UnloadCoverSprite")?;
        media
            .class()
            .find_method_by_vtable(interface, declared.slot())
    });
    let Some(implementation) = implementation else {
        error!("Failed to find UnloadCoverSprite");
        return;
    };
    // SAFETY: it takes no arguments and returns void.
    if let Err(error) = unsafe { implementation.invoke_unchecked::<_, _, (), 0>(media, ()) } {
        error!("UnloadCoverSprite threw: {error:?}");
    }
}
