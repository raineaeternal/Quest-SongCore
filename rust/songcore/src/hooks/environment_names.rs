//! Finds environments for levels that spell the regular name where the game
//! expects the serialized one.

use bs_cordl::GlobalNamespace::{EnvironmentInfoSO, EnvironmentsListModel};
use quest_hook::hook;
use quest_hook::libil2cpp::{Gc, Il2CppString};

pub fn install() {
    install!(environment_by_serialized_name,);
}

#[hook("", "EnvironmentsListModel", "GetEnvironmentInfoBySerializedName")]
fn environment_by_serialized_name(
    this: &mut EnvironmentsListModel,
    serialized_name: Gc<Il2CppString>,
) -> Gc<EnvironmentInfoSO> {
    let found = environment_by_serialized_name.original(this, serialized_name);
    if !found.is_null() || serialized_name.is_null() {
        return found;
    }

    // This should be a rare case.
    let wanted = serialized_name.to_string_lossy();
    let Some(infos) = this._envInfos.as_ref() else {
        return found;
    };
    for info in infos.as_slice().iter() {
        let name_matches = info
            .as_ref()
            .and_then(|info| info._environmentName.as_ref())
            .is_some_and(|name| name.to_string_lossy() == wanted);
        if name_matches {
            return *info;
        }
    }
    found
}
