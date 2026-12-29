//! The icons in the folders of levels: those of contributors and characteristics.

use std::fs;
use std::path::Path;
use std::sync::Mutex;

use anyhow::{Context, Result};
use bs_cordl::System::Collections::Generic::Dictionary_2;
use bs_cordl::UnityEngine::{Object, Sprite};
use log::{error, warn};
use quest_hook::libil2cpp::{Gc, GcTracked, Il2CppString, SafePtr};

use crate::bridge::sc_icon_from_array;
use crate::runtime::assert_main_thread;
use crate::utils::ExceptionText;

const MAX_ICONS: usize = 50;

/// Icons by path. One that could not be decoded is null.
pub type IconDictionary = Dictionary_2<Gc<Il2CppString>, Gc<Sprite>>;

/// The last used icons, so that selecting a level again does not decode them again.
pub struct PathIcons {
    /// The C++ `IconCache` has it in a field too. Unity unloads a sprite that it cannot reach from
    /// the fields of the game's objects, and it does not look at a `SafePtr`.
    icons: SafePtr<IconDictionary>,
    /// The paths in `icons`. The last used one is last.
    used: Mutex<Vec<String>>,
}

impl PathIcons {
    pub fn new() -> Result<Self> {
        let icons = IconDictionary::New_0().exception_text()?;
        let icons = icons.as_nonnull().context("the dictionary is null")?;
        Ok(PathIcons { icons: SafePtr::new(icons), used: Mutex::default() })
    }

    /// For the field of `IconCache`.
    pub fn dictionary(&self) -> Gc<IconDictionary> {
        self.icons.as_gc()
    }

    /// Null if there is no such file, or it is not an image. Main thread.
    pub fn get(&self, path: &Path) -> Gc<Sprite> {
        self.try_get(path).unwrap_or_else(|error| {
            error!("Cannot get the icon {}: {error:#}", path.display());
            Gc::null()
        })
    }

    fn try_get(&self, path: &Path) -> Result<Gc<Sprite>> {
        // Unity only makes sprites there.
        assert_main_thread();
        let mut icons = self.icons.as_weak();
        let mut used = self.used.lock().expect("the icons lock is never poisoned");
        let name = path.to_string_lossy().into_owned();
        let key = Il2CppString::new(&name);

        let mut icon: Gc<Sprite> = Gc::null();
        if icons.TryGetValue(key, (&mut icon).into()).exception_text()? {
            used.retain(|other| *other != name);
            used.push(name);
            return Ok(icon);
        }

        let image = match fs::read(path) {
            Ok(image) => image,
            Err(error) => {
                warn!("Cannot read the icon {}: {error}", path.display());
                return Ok(Gc::null());
            }
        };
        // SAFETY: `image` is readable.
        let icon = unsafe { sc_icon_from_array(image.as_ptr(), image.len()) };
        icons.Add(key, icon).exception_text()?;
        used.push(name);
        if used.len() > MAX_ICONS {
            let oldest = used.remove(0);
            self.remove(&oldest);
        }
        Ok(icon)
    }

    /// Destroys them all, because the game ends. Main thread.
    pub fn clear(&self) {
        // Unity only destroys objects there.
        assert_main_thread();
        for name in self.used.lock().expect("the icons lock is never poisoned").drain(..) {
            self.remove(&name);
        }
    }

    fn remove(&self, name: &str) {
        if let Err(error) = self.try_remove(name) {
            error!("Cannot destroy the icon {name}: {error:#}");
        }
    }

    fn try_remove(&self, name: &str) -> Result<()> {
        let mut icons = self.icons.as_weak();
        let key = Il2CppString::new(name);
        let mut icon: Gc<Sprite> = Gc::null();
        icons.TryGetValue(key, (&mut icon).into()).exception_text()?;
        icons.Remove_TKey0(key).exception_text()?;
        let Some(icon) = icon.as_nonnull().filter(|icon| icon.is_awake()) else {
            return Ok(());
        };
        Object::Destroy_Object1(icon.as_gc().cast::<Object>()?).exception_text()?;
        Ok(())
    }
}
