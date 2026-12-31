//! Tells the game every custom level and pack is owned, as the store check
//! it would run is ifd out on quest.

use bs_cordl::GlobalNamespace::{BeatmapLevelsEntitlementModel, EntitlementStatus};
use bs_cordl::System::Threading::CancellationToken;
use bs_cordl::System::Threading::Tasks::Task_1;
use quest_hook::hook;
use quest_hook::libil2cpp::{Gc, Il2CppString};

use crate::hooks::{completed_task, custom_id};
use crate::{CUSTOM_LEVEL_PREFIX, CUSTOM_PACK_PREFIX};

pub fn install() {
    install!(level_entitlement, pack_entitlement,);
}

#[hook("", "BeatmapLevelsEntitlementModel", "GetLevelEntitlementStatusAsync")]
fn level_entitlement(
    this: &mut BeatmapLevelsEntitlementModel,
    level_id: Gc<Il2CppString>,
    token: CancellationToken,
) -> Gc<Task_1<EntitlementStatus>> {
    if custom_id(level_id, CUSTOM_LEVEL_PREFIX) {
        return completed_task(EntitlementStatus::Owned);
    }
    level_entitlement.original(this, level_id, token)
}

#[hook("", "BeatmapLevelsEntitlementModel", "GetPackEntitlementStatusAsync")]
fn pack_entitlement(
    this: &mut BeatmapLevelsEntitlementModel,
    pack_id: Gc<Il2CppString>,
    token: CancellationToken,
) -> Gc<Task_1<EntitlementStatus>> {
    if custom_id(pack_id, CUSTOM_PACK_PREFIX) {
        return completed_task(EntitlementStatus::Owned);
    }
    pack_entitlement.original(this, pack_id, token)
}
