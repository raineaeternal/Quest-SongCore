//! The C++ `RuntimeSongLoader`, and the last one to ask for anything.

use std::sync::RwLock;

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
}

/// The last `RuntimeSongLoader` to ask for anything, for calls that have no
/// owner of their own, like the C ABI and the Refresh button's C++ class.
static HOST: RwLock<Option<Host>> = RwLock::new(None);

pub(super) fn update_last_host(host: Host) {
    *HOST.write().expect("the host lock is never poisoned") = Some(host);
}

pub(super) fn read_last_host() -> Option<Host> {
    HOST.read().expect("the host lock is never poisoned").clone()
}

/// The last `RuntimeSongLoader`, for the queries that C++ answers, like the
/// load progress.
pub fn read_owner() -> Option<Gc<RuntimeSongLoader>> {
    read_last_host().map(|host| host.owner.as_gc())
}

/// `RuntimeSongLoader::RefreshLevelPacks`, for the C ABI.
pub fn update_level_packs() {
    if let Some(host) = read_last_host() {
        // SAFETY: `host` keeps the loader alive through the call.
        unsafe { sc_refresh_level_packs(host.owner.as_gc()) };
    }
}
