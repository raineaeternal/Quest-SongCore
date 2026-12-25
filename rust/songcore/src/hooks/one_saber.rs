//! Applies a map's one saber override before the sabers are set up. The
//! level's request itself is in the injected `OneSaberOverride`.

use bs_cordl::GlobalNamespace::{SaberManager, SaberManager_InitData};
use lapiz_rs::affinity_hook;
use lapiz_rs::zenject::DiContainer;
use log::error;
use quest_hook::libil2cpp::write_barrier;

use crate::overrides::OneSaberOverride;

pub fn install(container: &mut DiContainer) {
    install_in!(container, saber_manager_start,);
}

#[affinity_hook("", "SaberManager", "Start")]
#[inject(OneSaberOverride)]
fn saber_manager_start(this: &mut SaberManager) {
    let level = saber_manager_start.injected();
    if let Some(one_saber) = level.as_ref().and_then(OneSaberOverride::one_saber)
        && let Some(current) = this._initData.as_ref()
    {
        let saber_type = current.oneSaberType;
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
