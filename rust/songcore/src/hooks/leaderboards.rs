//! Shows why a custom level's leaderboard is empty, instead of the game's
//! ifd-out check's silence.

use anyhow::Result;
use bs_cordl::BGLib::Polyglot::Localization;
use bs_cordl::GlobalNamespace::PlatformLeaderboardViewController;
use log::error;
use quest_hook::hook;
use quest_hook::libil2cpp::Il2CppString;

use crate::CUSTOM_LEVEL_PREFIX;
use crate::hooks::custom_id;
use crate::utils::ExceptionText;

pub fn install() {
    install!(refresh_leaderboard);
}

#[hook("", "PlatformLeaderboardViewController", "Refresh")]
fn refresh_leaderboard(
    this: &mut PlatformLeaderboardViewController,
    show_loading_indicator: bool,
    clear: bool,
) {
    if !custom_id(this._beatmapKey.levelId, CUSTOM_LEVEL_PREFIX) {
        refresh_leaderboard.original(this, show_loading_indicator, clear);
        return;
    }
    if let Err(error) = show_not_supported(this) {
        error!("Cannot show that custom levels have no leaderboard: {error:#}");
    }
}

fn show_not_supported(this: &mut PlatformLeaderboardViewController) -> Result<()> {
    this.StopAllCoroutines().exception_text()?;
    this.ClearContent().exception_text()?;
    let key = Il2CppString::new("CUSTOM_LEVELS_LEADERBOARDS_NOT_SUPPORTED");
    let text = Localization::Get(key).exception_text()?;
    if let Some(mut loading) = this._loadingControl.as_nonnull() {
        loading.ShowText(text, false).exception_text()?;
    }
    Ok(())
}
