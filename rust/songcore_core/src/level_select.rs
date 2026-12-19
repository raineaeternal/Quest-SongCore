//! `LevelSelect.cpp`: tells mods which level the player selected.

use std::sync::Mutex;

use bs_cordl::GlobalNamespace::{BeatmapLevel, BeatmapLevelPack, StandardLevelDetailViewController};
use log::error;
use quest_hook::libil2cpp::{Gc, SafePtr};
use song_load_rs::details::DifficultyDetails;
use songcore_il2cpp::{Class, Object, delegate};

use crate::characteristics;
use crate::event::Event;
use crate::songs::{self, Level};
use crate::types::BeatmapKey;
use crate::util::Any;

const OWNED_AND_READY: i32 = 1;

#[derive(Clone)]
pub struct LevelWasSelected {
    pub level_pack: Gc<BeatmapLevelPack>,
    pub beatmap_level: Gc<BeatmapLevel>,
    pub beatmap_key: BeatmapKey,
    pub is_custom: bool,
    pub is_wip: bool,
    pub level_id: String,
    pub hash: String,
    pub custom_level: Option<Level>,
    /// Set when the level's Info.dat has details for this difficulty.
    pub characteristic_name: Option<String>,
}

impl LevelWasSelected {
    pub fn difficulty_details(&self) -> Option<&DifficultyDetails> {
        let level = self.custom_level.as_ref()?;
        let name = self.characteristic_name.as_deref()?;
        level
            .details
            .as_ref()?
            .difficulty(name, self.beatmap_key.difficulty.0)
    }
}

pub static LEVEL_WAS_SELECTED: Event<LevelWasSelected> = Event::new();

struct Service {
    controller: SafePtr<StandardLevelDetailViewController>,
    difficulty_changed: SafePtr<Any>,
    content_changed: SafePtr<Any>,
}

static SERVICE: Mutex<Option<Service>> = Mutex::new(None);

fn controller() -> Gc<StandardLevelDetailViewController> {
    SERVICE
        .lock()
        .unwrap()
        .as_ref()
        .map(|service| service.controller.as_weak())
        .unwrap_or_default()
}

/// The delegate class of an event's `add_` method.
fn handler_class(controller: &mut StandardLevelDetailViewController, add: &str) -> Class {
    crate::util::object(controller)
        .class()
        .methods()
        .iter()
        .find(|method| method.name() == add && method.parameters().len() == 1)
        .map(|method| Class(std::ptr::from_ref(method.parameters()[0].ty().class()).cast_mut().cast()))
        .unwrap_or(Class::NULL)
}

fn gc(object: Object) -> Gc<Any> {
    Gc::new(object.0.cast())
}

pub fn initialize(controller: Gc<StandardLevelDetailViewController>) {
    let mut controller_gc = controller;
    let Some(controller_ref) = controller_gc.as_mut() else {
        return;
    };
    let difficulty_changed = gc(delegate::object(
        handler_class(controller_ref, "add_didChangeDifficultyBeatmapEvent"),
        |_| start_level_was_selected_invoke(),
    ));
    let content_changed = gc(delegate::object_int(
        handler_class(controller_ref, "add_didChangeContentEvent"),
        |_, content| {
            if content == OWNED_AND_READY {
                start_level_was_selected_invoke();
            }
        },
    ));
    if difficulty_changed.is_null() || content_changed.is_null() {
        error!("Failed to create level select delegates");
        return;
    }
    if let Err(error) = controller_ref.add_didChangeDifficultyBeatmapEvent(crate::util::cast(difficulty_changed)) {
        error!("add_didChangeDifficultyBeatmapEvent threw: {error:?}");
    }
    if let Err(error) = controller_ref.add_didChangeContentEvent(crate::util::cast(content_changed)) {
        error!("add_didChangeContentEvent threw: {error:?}");
    }
    *SERVICE.lock().expect("the level select lock is never poisoned") = Some(Service {
        controller: SafePtr::new(controller),
        difficulty_changed: SafePtr::new(difficulty_changed),
        content_changed: SafePtr::new(content_changed),
    });
}

pub fn dispose() {
    let Some(service) = SERVICE.lock().expect("the level select lock is never poisoned").take() else {
        return;
    };
    let mut controller = service.controller.as_weak();
    if let Some(controller) = controller.as_mut() {
        if let Err(error) =
            controller.remove_didChangeDifficultyBeatmapEvent(crate::util::cast(service.difficulty_changed.as_weak()))
        {
            error!("remove_didChangeDifficultyBeatmapEvent threw: {error:?}");
        }
        if let Err(error) = controller.remove_didChangeContentEvent(crate::util::cast(service.content_changed.as_weak())) {
            error!("remove_didChangeContentEvent threw: {error:?}");
        }
    }
}

pub fn selected_level_pack() -> Gc<BeatmapLevelPack> {
    controller().as_ref().map(|controller| controller._pack).unwrap_or_default()
}

pub fn selected_beatmap_level() -> Gc<BeatmapLevel> {
    let mut controller = controller();
    let Some(controller) = controller.as_mut() else {
        return Gc::null();
    };
    controller.get_beatmapLevel().unwrap_or_else(|error| {
        error!("StandardLevelDetailViewController.get_beatmapLevel threw: {error:?}");
        Gc::null()
    })
}

pub fn selected_beatmap_key() -> Option<BeatmapKey> {
    let mut controller = controller();
    crate::util::call::<_, BeatmapKey, 0>(crate::util::object(controller.as_mut()?), "get_beatmapKey", ())
}

fn start_level_was_selected_invoke() {
    let beatmap_level = selected_beatmap_level();
    if beatmap_level.is_null() {
        return;
    }
    let Some(beatmap_key) = selected_beatmap_key() else {
        return;
    };
    let level_id = beatmap_key.level_id();
    let mut args = LevelWasSelected {
        level_pack: selected_level_pack(),
        beatmap_level,
        beatmap_key,
        is_custom: false,
        is_wip: false,
        level_id,
        hash: String::new(),
        custom_level: songs::level_by_object(beatmap_level),
        characteristic_name: None,
    };
    if args.custom_level.is_some() {
        args.is_custom = true;
        handle_custom_level_was_selected(&mut args);
    }
    LEVEL_WAS_SELECTED.invoke(&args);
}

fn handle_custom_level_was_selected(args: &mut LevelWasSelected) {
    args.is_wip = args.level_id.ends_with(" WIP");
    let rest = args.level_id.get(crate::CUSTOM_LEVEL_PREFIX.len()..).unwrap_or_default();
    let end = rest.len() - if args.is_wip { 4 } else { 0 };
    args.hash = rest[..end].to_owned();

    let Some(level) = &args.custom_level else {
        return;
    };
    let Some(details) = &level.details else {
        return;
    };
    let Some(characteristic) = characteristics::by_characteristic(args.beatmap_key.characteristic) else {
        return;
    };
    let name = characteristic.serialized_name;
    if details.difficulty(&name, args.beatmap_key.difficulty.0).is_some() {
        args.characteristic_name = Some(name);
    }
}
