//! Keeps the play buttons as `PlayButtonsUpdater` set them, because the game enables them each time
//! that it shows a level.

use bs_cordl::GlobalNamespace::{
    StandardLevelDetailView, StandardLevelDetailViewController_ContentType as ContentType,
};
use lapiz_rs::affinity_hook;
use lapiz_rs::zenject::DiContainer;
use log::error;

use crate::play_buttons::PlayButtonsUpdater;

pub fn install(container: &mut DiContainer) {
    install_in!(container, show_content);
}

#[affinity_hook("", "StandardLevelDetailView", "ShowContent")]
#[inject(PlayButtonsUpdater)]
fn show_content(this: &mut StandardLevelDetailView, content_type: ContentType, progress: f32) {
    let is_ready = matches!(content_type, ContentType::OwnedAndReady);
    show_content.original(this, content_type, progress);

    if is_ready
        && let Some(buttons) = show_content.injected().as_ref()
        && let Err(error) = buttons.apply(this.into())
    {
        error!("Cannot update the play buttons: {error:#}");
    }
}
