//! Shows why a custom level's leaderboard is empty, instead of the game's
//! ifd-out check's silence.
//!
//! The view controller and its `LoadingControl` are reached by name: their
//! bs_cordl features would pull about 30 more types into the build.

use bs_cordl::BGLib::Polyglot::Localization;
use log::error;
use quest_hook::hook;
use quest_hook::libil2cpp::{Gc, Il2CppObject, Il2CppString};

use crate::hooks::custom_id;
use crate::types::BeatmapKey;
use crate::utils::call;

pub fn install() {
    install!(refresh_leaderboard,);
}

/// `this._beatmapKey.levelId`, or null when the field is missing.
fn level_id(this: &mut Il2CppObject) -> Gc<Il2CppString> {
    match this.class().find_field("_beatmapKey") {
        Some(field) => field.load::<BeatmapKey>(this).level_id,
        None => {
            error!("PlatformLeaderboardViewController has no _beatmapKey");
            Gc::null()
        }
    }
}

// `this` is a `PlatformLeaderboardViewController`.
#[hook("", "PlatformLeaderboardViewController", "Refresh")]
fn refresh_leaderboard(this: &mut Il2CppObject, show_loading_indicator: bool, clear: bool) {
    if !custom_id(level_id(this), "custom_level_") {
        refresh_leaderboard.original(this, show_loading_indicator, clear);
        return;
    }

    let _: Option<()> = call(this, "StopAllCoroutines", ());
    let _: Option<()> = call(this, "ClearContent", ());
    let message = Il2CppString::new("CUSTOM_LEVELS_LEADERBOARDS_NOT_SUPPORTED");
    let text = match Localization::Get(message) {
        Ok(text) => text,
        Err(error) => return error!("Localization::Get threw: {error:?}"),
    };
    let Some(field) = this.class().find_field("_loadingControl") else {
        return error!("PlatformLeaderboardViewController has no _loadingControl");
    };
    let mut loading = field.load::<Gc<Il2CppObject>>(this);
    if let Some(loading) = loading.as_mut() {
        let _: Option<()> = call(loading, "ShowText", (text, false));
    }
}
