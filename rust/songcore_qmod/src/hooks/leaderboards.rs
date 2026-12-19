//! Shows why a custom level's leaderboard is empty, instead of the game's
//! ifd-out check's silence.

use bs_cordl::BGLib::Polyglot::Localization;
use bs_cordl::GlobalNamespace::PlatformLeaderboardViewController;
use log::error;
use quest_hook::hook;
use quest_hook::libil2cpp::Il2CppString;

use crate::hooks::custom_id;

pub fn install() {
    install!(refresh_leaderboard,);
}

#[hook("", "PlatformLeaderboardViewController", "Refresh")]
fn refresh_leaderboard(
    this: &mut PlatformLeaderboardViewController,
    show_loading_indicator: bool,
    clear: bool,
) {
    if !custom_id(this._beatmapKey.levelId, "custom_level_") {
        refresh_leaderboard.original(this, show_loading_indicator, clear);
        return;
    }

    let _ = this.StopAllCoroutines();
    let _ = this.ClearContent();
    let message = Il2CppString::new("CUSTOM_LEVELS_LEADERBOARDS_NOT_SUPPORTED");
    match Localization::Get(message) {
        Ok(text) => {
            if let Err(error) = this._loadingControl.ShowText(text, false) {
                error!("ShowText threw: {error:?}");
            }
        }
        Err(error) => error!("Localization::Get threw: {error:?}"),
    }
}
