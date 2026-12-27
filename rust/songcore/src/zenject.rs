//! SongCore's Zenject bindings, through lapiz_rs.
//!
//! lapiz_rs hands over the `DiContainer` of each scene, and `bind` binds into
//! it by `System.Type`.
//!
//! TODO: port the service classes to Rust. Blocked: lapiz_rs installs and
//! hooks, but neither it nor quest-hook can declare a managed class, so they
//! stay C++ custom types, which `bind` looks up by name.

use std::ptr::NonNull;

use anyhow::{Context, Result};
use bs_cordl::Zenject::DiContainer;
use lapiz_rs::Zenjector;
use log::error;
use quest_hook::libil2cpp::{Gc, Il2CppClass, NonNullGc};

use crate::utils::ExceptionText;

pub use lapiz_rs::Location;

/// The `DiContainer` of the scene being installed.
pub type Container = NonNullGc<DiContainer>;

/// The SongCore classes Zenject constructs.
#[derive(Clone, Copy, Debug)]
pub enum Service {
    LevelLoader,
    RuntimeSongLoader,
    IconCache,
    NavigationControllerUpdater,
    PlayButtonsUpdater,
    RequirementsListManager,
    ColorsOptions,
    ProgressBar,
    DeleteLevelButton,
    RefreshSongButton,
    LevelSelect,
    RotationSpawnLinesOverride,
    OneSaberOverride,
}

impl Service {
    /// The namespace and name its `DECLARE_CLASS_CODEGEN` in `cpp/include`
    /// gives it. custom-types keeps the C++ spelling of the namespace.
    fn class_name(self) -> (&'static str, &'static str) {
        match self {
            Service::LevelLoader => ("SongCore::SongLoader", "LevelLoader"),
            Service::RuntimeSongLoader => ("SongCore::SongLoader", "RuntimeSongLoader"),
            Service::IconCache => ("SongCore::UI", "IconCache"),
            Service::NavigationControllerUpdater => {
                ("SongCore::SongLoader", "NavigationControllerUpdater")
            }
            Service::PlayButtonsUpdater => ("SongCore::UI", "PlayButtonsUpdater"),
            Service::RequirementsListManager => ("SongCore::UI", "RequirementsListManager"),
            Service::ColorsOptions => ("SongCore::UI", "ColorsOptions"),
            Service::ProgressBar => ("SongCore::UI", "ProgressBar"),
            Service::DeleteLevelButton => ("SongCore::UI", "DeleteLevelButton"),
            Service::RefreshSongButton => ("SongCore::UI", "RefreshSongButton"),
            Service::LevelSelect => ("SongCore", "LevelSelect"),
            Service::RotationSpawnLinesOverride => {
                ("SongCore::Overrides", "RotationSpawnLinesOverride")
            }
            Service::OneSaberOverride => ("SongCore::Overrides", "OneSaberOverride"),
        }
    }
}

/// Calls `function` with each `DiContainer` at `location` while its scene
/// installs.
pub fn install(zenjector: Zenjector, location: Location, function: fn(Container)) {
    // lapiz_rs and bs_cordl each declare `Zenject.DiContainer`; the object is
    // the same.
    let installed = zenjector.install(location, move |container| {
        function(NonNull::from(container).cast::<DiContainer>().into())
    });
    if let Err(e) = installed {
        error!("Cannot install the bindings for {location:?}: {e}");
    }
}

/// `BindInterfacesAndSelfTo(service).AsSingle().NonLazy()`.
pub fn bind(container: Container, service: Service) {
    if let Err(e) = try_bind(container, service) {
        error!("Cannot bind {service:?}: {e:#}");
    }
}

fn try_bind(mut container: Container, service: Service) -> Result<()> {
    let (namespace, name) = service.class_name();
    let class = Il2CppClass::find(namespace, name)
        .with_context(|| format!("{namespace}.{name} is not registered"))?;
    let ty: Gc<bs_cordl::System::Type> = Gc::new(class.ty().reflection_object()).cast()?;

    container
        .BindInterfacesAndSelfTo_Type1(ty)
        .exception_text()?
        .AsSingle()
        .exception_text()?
        .NonLazy()
        .exception_text()?;

    Ok(())
}
