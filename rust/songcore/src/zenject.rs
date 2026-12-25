//! SongCore's Zenject bindings, through lapiz_rs.
//!
//! lapiz_rs hands over the `DiContainer` of each scene, and `bind` binds into
//! it by `System.Type`.
//!
//! The services are C++ custom types, which `bind` looks up by name. Those with
//! state in Rust are mirrored there, like `songs::RuntimeSongLoader`, so that
//! Rust can resolve them and inject them into affinity hooks.

use std::ptr::NonNull;

use anyhow::{Context, Result};
use bs_cordl::Zenject::DiContainer;
use lapiz_rs::Zenjector;
use log::error;
use quest_hook::libil2cpp::{Gc, Il2CppClass, NonNullGc, RefType};

use crate::utils::ExceptionText;

pub use lapiz_rs::Location;

/// The SongCore classes Zenject constructs.
#[derive(Clone, Copy, Debug)]
pub enum Service {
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
    ObstacleMergingOverride,
}

impl Service {
    /// The namespace and name its `DECLARE_CLASS_CODEGEN` in `cpp/include`
    /// gives it. custom-types keeps the C++ spelling of the namespace.
    fn class_name(self) -> (&'static str, &'static str) {
        match self {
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
            Service::ObstacleMergingOverride => ("SongCore::Overrides", "ObstacleMergingOverride"),
        }
    }
}

/// Calls `function` with each `DiContainer` at `location` while its scene
/// installs.
pub fn install(zenjector: Zenjector, location: Location, function: fn(NonNullGc<DiContainer>)) {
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
pub fn bind(container: NonNullGc<DiContainer>, service: Service) {
    if let Err(e) = try_bind(container, service) {
        error!("Cannot bind {service:?}: {e:#}");
    }
}

/// `container.Resolve<T>()`.
pub fn resolve<T: RefType>(mut container: NonNullGc<DiContainer>) -> Result<NonNullGc<T>> {
    let object = container
        .Resolve_Type3(type_object(T::class())?)
        .exception_text()?;
    object
        .cast::<T>()?
        .as_nonnull()
        .with_context(|| format!("{} is null", T::CLASS_NAME))
}

/// `container.TryResolve<T>()`, null without a binding.
pub fn try_resolve<T: RefType>(mut container: NonNullGc<DiContainer>) -> Result<Gc<T>> {
    let object = container
        .TryResolve_Type1(type_object(T::class())?)
        .exception_text()?;
    if object.is_null() {
        return Ok(Gc::null());
    }
    Ok(object.cast::<T>()?)
}

/// The same container, as lapiz_rs declares it.
pub fn to_lapiz(container: NonNullGc<DiContainer>) -> &'static mut lapiz_rs::zenject::DiContainer {
    // SAFETY: both name `Zenject.DiContainer`, which the caller keeps alive.
    unsafe { NonNull::from(container).cast().as_mut() }
}

fn type_object(class: &Il2CppClass) -> Result<Gc<bs_cordl::System::Type>> {
    Ok(Gc::new(class.ty().reflection_object()).cast()?)
}

fn try_bind(mut container: NonNullGc<DiContainer>, service: Service) -> Result<()> {
    let (namespace, name) = service.class_name();
    let class = Il2CppClass::find(namespace, name)
        .with_context(|| format!("{namespace}.{name} is not registered"))?;

    container
        .BindInterfacesAndSelfTo_Type1(type_object(class)?)
        .exception_text()?
        .AsSingle()
        .exception_text()?
        .NonLazy()
        .exception_text()?;

    Ok(())
}
