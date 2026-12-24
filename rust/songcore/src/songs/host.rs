//! The C++ `RuntimeSongLoader`, and the last one to ask for anything.

use std::sync::RwLock;

use lapiz_rs::task::UnityExecutor;
use quest_hook::libil2cpp::{Gc, Il2CppObject, SafePtr, unsafe_impl_reference_type};

use crate::bridge::sc_refresh_level_packs;
use crate::loader::Loader;

/// The C++ `SongCore.SongLoader.RuntimeSongLoader`. Rust never reads it;
/// an owner is only ever handed back to C++, and bs_cordl has nothing to say
/// about a class the mod itself makes.
#[repr(C)]
pub struct RuntimeSongLoader {
    object: Il2CppObject,
}
unsafe_impl_reference_type!(in quest_hook::libil2cpp for RuntimeSongLoader.object =>
    SongCore.SongLoader.RuntimeSongLoader);

/// The running game's `RuntimeSongLoader`, which a soft restart replaces.
#[derive(Clone)]
pub struct Host {
    pub owner: SafePtr<RuntimeSongLoader>,
    /// Its objects belong to `owner`, which keeps them alive.
    pub loader: Loader,
    /// That game's main thread. Work on it is cancelled when the game restarts.
    pub main: UnityExecutor,
}

/// The last `RuntimeSongLoader` to ask for anything, for calls that have no
/// owner of their own, like the C ABI and the Refresh button's C++ class.
static HOST: RwLock<Option<Host>> = RwLock::new(None);

pub(super) fn remember(host: Host) {
    *HOST.write().expect("the host lock is never poisoned") = Some(host);
}

pub(super) fn last_host() -> Option<Host> {
    HOST.read().expect("the host lock is never poisoned").clone()
}

/// The last `RuntimeSongLoader`, for the queries that C++ answers, like the
/// load progress.
pub fn owner() -> Option<Gc<RuntimeSongLoader>> {
    last_host().map(|host| host.owner.as_gc())
}

/// `RuntimeSongLoader::RefreshLevelPacks` in the next frame, for the C ABI.
pub fn refresh_level_packs() {
    if let Some(host) = last_host() {
        // SAFETY: `owner` is alive, and this is the main thread.
        host.main
            .spawn(async move { unsafe { sc_refresh_level_packs(host.owner.as_gc()) } });
    }
}
