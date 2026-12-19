//! Re-enables the custom levels tab, which quest ships with off.

use bs_cordl::GlobalNamespace::SinglePlayerLevelSelectionFlowCoordinator;
use quest_hook::hook;

pub fn install() {
    install!(enable_custom_levels,);
}

#[hook(
    "",
    "SinglePlayerLevelSelectionFlowCoordinator",
    "get_enableCustomLevels"
)]
#[allow(unused_variables)]
fn enable_custom_levels(this: &mut SinglePlayerLevelSelectionFlowCoordinator) -> bool {
    true
}
