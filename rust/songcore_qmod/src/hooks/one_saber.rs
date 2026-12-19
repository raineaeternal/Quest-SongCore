//! Applies a map's one saber override before the sabers are set up. The
//! level's request itself lives in `crate::overrides`.

use bs_cordl::GlobalNamespace::{SaberManager, SaberManager_InitData, SaberType};
use log::error;
use quest_hook::hook;
use quest_hook::libil2cpp::write_barrier;

use crate::overrides;

pub fn install() {
    install!(saber_manager_start,);
}

#[hook("", "SaberManager", "Start")]
fn saber_manager_start(this: &mut SaberManager) {
    if let Some(one_saber) = overrides::one_saber()
        && let Some(current) = this._initData.as_ref()
    {
        #[allow(clippy::needless_match)] // `SaberType` is not `Copy`
        let saber_type = match current.oneSaberType {
            SaberType::SaberA => SaberType::SaberA,
            SaberType::SaberB => SaberType::SaberB,
        };
        match SaberManager_InitData::New(one_saber, saber_type) {
            Ok(data) => {
                this._initData = data;
                write_barrier(&mut this._initData);
            }
            Err(error) => error!("SaberManager.InitData failed: {error:?}"),
        }
    }
    saber_manager_start.original(this);
}
