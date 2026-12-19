//! `IconCache.cpp`: SongCore's own icons, and up to 50 icons from level
//! folders, least recently used first out.

use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use bs_cordl::UnityEngine::Sprite;
use quest_hook::libil2cpp::{Gc, SafePtr};
use songcore_core::assets;
use log::warn;

use crate::unity;

const MAX_ICON_CACHE_COUNT: usize = 50;

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Icon {
    Colors,
    Environment,
    ExtraDiffs,
    Folder,
    HaveReq,
    Info,
    OneSaber,
    MissingReq,
    Standard,
    Warning,
    HaveSuggestion,
    MissingSuggestion,
    Delete,
}

impl Icon {
    fn bytes(self) -> &'static [u8] {
        match self {
            Self::Colors => assets::COLORS,
            Self::Environment => assets::ENVIRONMENT,
            Self::ExtraDiffs => assets::EXTRA_DIFFS_ICON,
            Self::Folder => assets::FOLDER_ICON,
            Self::HaveReq => assets::GREEN_CHECK,
            Self::Info => assets::INFO,
            Self::OneSaber => assets::ONE_SABER,
            Self::MissingReq => assets::RED_X,
            Self::Standard => assets::STANDARD,
            Self::Warning => assets::WARNING,
            Self::HaveSuggestion => assets::YELLOW_CHECK,
            Self::MissingSuggestion => assets::YELLOW_X,
            Self::Delete => assets::DELETE_ICON,
        }
    }
}

#[derive(Default)]
struct Cache {
    path_icons: HashMap<PathBuf, SafePtr<Sprite>>,
    last_used: VecDeque<PathBuf>,
    icons: HashMap<Icon, SafePtr<Sprite>>,
}

static CACHE: Mutex<Option<Cache>> = Mutex::new(None);

fn load_sprite(bytes: &[u8]) -> Gc<Sprite> {
    Gc::new(songcore_il2cpp::bsml::sprite_load_raw(bytes).0.cast())
}

/// The ctor. Only the first instance is used.
pub fn initialize() {
    let mut cache = CACHE.lock().expect("the icon cache lock is never poisoned");
    if cache.is_none() {
        *cache = Some(Cache::default());
    }
}

pub fn dispose() {
    let Some(cache) = CACHE.lock().expect("the icon cache lock is never poisoned").take() else {
        return;
    };
    for sprite in cache.path_icons.values().chain(cache.icons.values()) {
        unity::destroy(songcore_core::util::cast(sprite.as_weak()));
    }
}

pub fn is_initialized() -> bool {
    CACHE.lock().expect("the icon cache lock is never poisoned").is_some()
}

/// Null while there is no cache.
pub fn icon(icon: Icon) -> Gc<Sprite> {
    let mut guard = CACHE.lock().expect("the icon cache lock is never poisoned");
    let Some(cache) = guard.as_mut() else {
        return Gc::null();
    };
    if let Some(sprite) = cache.icons.get(&icon) {
        return sprite.as_weak();
    }
    let sprite = load_sprite(icon.bytes());
    if !sprite.is_null() {
        cache.icons.insert(icon, SafePtr::new(sprite));
    }
    sprite
}

/// `GetIconForPath`.
pub fn icon_for_path(path: &Path) -> Gc<Sprite> {
    if path.as_os_str().is_empty() {
        return Gc::null();
    }
    let mut guard = CACHE.lock().expect("the icon cache lock is never poisoned");
    let Some(cache) = guard.as_mut() else {
        return Gc::null();
    };
    if let Some(sprite) = cache.path_icons.get(path) {
        let sprite = sprite.as_weak();
        path_was_used(cache, path);
        return sprite;
    }
    if !path.is_file() {
        warn!("Requested icon file @ {} did not exist!", path.display());
        return Gc::null();
    }
    let bytes = std::fs::read(path).unwrap_or_default();
    let sprite = load_sprite(&bytes);
    if !sprite.is_null() {
        cache.path_icons.insert(path.to_path_buf(), SafePtr::new(sprite));
    }
    path_was_used(cache, path);
    sprite
}

fn path_was_used(cache: &mut Cache, path: &Path) {
    if let Some(index) = cache.last_used.iter().position(|used| used == path) {
        cache.last_used.remove(index);
        cache.last_used.push_back(path.to_path_buf());
        return;
    }
    cache.last_used.push_back(path.to_path_buf());
    if cache.last_used.len() > MAX_ICON_CACHE_COUNT
        && let Some(oldest) = cache.last_used.pop_front()
        && let Some(sprite) = cache.path_icons.remove(&oldest)
    {
        unity::destroy(songcore_core::util::cast(sprite.as_weak()));
    }
}
