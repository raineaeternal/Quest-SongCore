//! Connects `song_ui_rs::requirements` to `RequirementsListManager` in C++,
//! which draws the cells. Declared in `cpp/include/songcore_rs.h`.

use std::ffi::{CString, c_char, c_void};
use std::os::unix::ffi::OsStrExt;
use std::path::Path;
use std::sync::{Arc, Mutex, MutexGuard};

use log::debug;
use quest_hook::libil2cpp::{Gc, Il2CppString};
use song_load_rs::beatmap::BeatmapSource;
use song_load_rs::details::LevelDetails;
use song_ui_rs::requirements::{
    Action, Cell, ColorPreview, DisablingMod, Icon, RequirementsList, Selection,
    create_color_preview,
};

use songcore_core::characteristics;
use songcore_core::config::CONFIG;
use songcore_core::loader::LevelInfo;
use songcore_core::registry::{capabilities, play_button};
use songcore_core::songs;
use songcore_core::types::BeatmapKey;

use crate::ffi::path;

/// `songcore_rs_requirement_cell`. Valid during the call it is passed to.
#[repr(C)]
pub struct CCell {
    text: *const u8,
    text_length: usize,
    sub_text: *const u8,
    sub_text_length: usize,
    icon: Icon,
    icon_path: *const c_char,
}

type CellSink = extern "C" fn(context: *mut c_void, cells: *const CCell, count: usize);
type EnvironmentNameReader = extern "C" fn(context: *mut c_void) -> Gc<Il2CppString>;

struct View {
    list: Mutex<RequirementsList>,
    sink: CellSink,
    context: *mut c_void,
}

// SAFETY: `songcore_rs_requirements_create` requires a context for any thread.
unsafe impl Send for View {}
unsafe impl Sync for View {}

impl View {
    fn list(&self) -> MutexGuard<'_, RequirementsList> {
        self.list.lock().expect("the list lock is never poisoned")
    }

    /// Changes the list, then has C++ draw it, without the lock.
    fn update(&self, change: impl FnOnce(&mut RequirementsList)) {
        let cells = {
            let mut list = self.list();
            change(&mut list);
            list.read_cells()
        };
        let icon_paths: Vec<Option<CString>> = cells
            .iter()
            .map(|cell| CString::new(cell.icon_path.as_ref()?.as_os_str().as_bytes()).ok())
            .collect();
        let cells: Vec<CCell> = cells.iter().zip(&icon_paths).map(to_c_cell).collect();
        (self.sink)(self.context, cells.as_ptr(), cells.len());
    }

    fn update_disabling_mods(&self, mods: &[play_button::DisablingMod]) {
        let mods: Vec<DisablingMod> = mods
            .iter()
            .map(|disabling| DisablingMod {
                id: String::from_utf8_lossy(&disabling.id).into_owned(),
                reason: String::from_utf8_lossy(&disabling.reason).into_owned(),
            })
            .collect();
        self.update(|list| list.update_disabling_mods(&mods));
    }
}

fn to_c_cell((cell, icon_path): (&Cell, &Option<CString>)) -> CCell {
    CCell {
        text: cell.text.as_ptr(),
        text_length: cell.text.len(),
        sub_text: cell.sub_text.as_ptr(),
        sub_text_length: cell.sub_text.len(),
        icon: cell.icon,
        icon_path: icon_path.as_ref().map_or(std::ptr::null(), |path| path.as_ptr()),
    }
}

/// `songcore_rs_requirements`.
pub struct Requirements {
    view: Arc<View>,
    subscription: u64,
}

/// # Safety
/// `sink` must be callable with `context` from any thread, until
/// `songcore_rs_requirements_delete`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn songcore_rs_requirements_create(
    sink: CellSink,
    context: *mut c_void,
) -> *mut Requirements {
    let view = Arc::new(View {
        list: Mutex::default(),
        sink,
        context,
    });
    let subscriber = view.clone();
    let subscription = play_button::DISABLING_MODS_CHANGED
        .subscribe(move |mods| subscriber.update_disabling_mods(mods));
    view.update_disabling_mods(&play_button::disabling_mods());
    Box::into_raw(Box::new(Requirements { view, subscription }))
}

/// # Safety
/// `requirements` must be null or from `songcore_rs_requirements_create`, and
/// is not valid afterwards.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn songcore_rs_requirements_delete(requirements: *mut Requirements) {
    if !requirements.is_null() {
        let requirements = unsafe { Box::from_raw(requirements) };
        play_button::DISABLING_MODS_CHANGED.unsubscribe(requirements.subscription);
    }
}

/// The custom data of the level's `Info.dat`. Reads the file for a level that
/// a mod made itself, which is not in the library.
fn read_level_details(level_id: &str, folder: &Path) -> Option<LevelDetails> {
    match songs::read_level_by_id(level_id) {
        Some((_, level)) => level.object.details.clone(),
        None => {
            LevelInfo::read(&BeatmapSource::Directory(folder.to_owned()))
                .ok()?
                .details
        }
    }
}

/// # Safety
/// `requirements` must be live, `level_folder` null or NUL-terminated, `key` a
/// live `BeatmapKey`, `read_environment_name` callable with
/// `environment_context` during the call, and `colors` writable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn songcore_rs_requirements_update_level(
    requirements: *const Requirements,
    level_folder: *const c_char,
    key: *const BeatmapKey,
    read_environment_name: EnvironmentNameReader,
    environment_context: *mut c_void,
    colors: *mut ColorPreview,
) -> bool {
    let view = unsafe { &(*requirements).view };
    if level_folder.is_null() {
        debug!("The selected level is not custom, it has no requirements");
        view.update(|list| list.update_level(None, |_| false, String::new));
        return false;
    }
    let folder = unsafe { path(level_folder) };
    let key = unsafe { *key };
    let level_id = key.level_id();

    let level = read_level_details(&level_id, folder);
    let characteristic = characteristics::by_characteristic(key.characteristic);
    let selection = level.as_ref().zip(characteristic).and_then(|(level, info)| {
        Some(Selection {
            details: level.difficulty(&info.serialized_name, key.difficulty.0)?,
            contributors: &level.contributors,
            level_folder: folder,
            is_wip: level_id.ends_with(" WIP"),
            is_one_saber_override_disabled: CONFIG
                .read()
                .expect("the config lock is never poisoned")
                .disable_one_saber_override,
        })
    });
    if selection.is_none() {
        debug!("{level_id} has no details for the selected difficulty");
    }
    view.update(|list| {
        list.update_level(
            selection.as_ref(),
            |capability| capabilities::is_registered(capability.as_bytes()),
            || {
                read_environment_name(environment_context)
                    .as_ref()
                    .map(Il2CppString::to_string_lossy)
                    .unwrap_or_default()
            },
        );
    });

    let custom_colors = selection.and_then(|selection| selection.details.custom_colors.as_ref());
    if let Some(custom_colors) = custom_colors {
        unsafe { *colors = create_color_preview(custom_colors) };
    }
    custom_colors.is_some()
}

/// `songcore_rs_requirement_action`: what C++ does with the list's window.
#[repr(C)]
pub enum ModalAction {
    Keep,
    ShowColors,
    Hide,
}

/// # Safety
/// `requirements` must be live.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn songcore_rs_requirements_select(
    requirements: *const Requirements,
    index: usize,
) -> ModalAction {
    let action = unsafe { &(*requirements).view }.list().read_action(index);
    match action {
        Action::Nothing => ModalAction::Keep,
        Action::ShowColors => ModalAction::ShowColors,
        Action::UpdateOneSaberOverride => {
            let mut config = CONFIG.write().expect("the config lock is never poisoned");
            config.disable_one_saber_override = !config.disable_one_saber_override;
            config.save();
            ModalAction::Hide
        }
    }
}
