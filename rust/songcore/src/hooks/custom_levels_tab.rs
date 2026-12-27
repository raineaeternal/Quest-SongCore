//! Re-enables the custom levels tab, which quest ships with off.

use quest_hook::hook;
use quest_hook::libil2cpp::Il2CppObject;

pub fn install() {
    install!(enable_custom_levels,);
}

// `this` is a `SinglePlayerLevelSelectionFlowCoordinator`. Naming it would
// pull about 150 bs_cordl types into the build for an unused parameter.
#[hook(
    "",
    "SinglePlayerLevelSelectionFlowCoordinator",
    "get_enableCustomLevels"
)]
#[allow(unused_variables)]
fn enable_custom_levels(this: &mut Il2CppObject) -> bool {
    true
}
