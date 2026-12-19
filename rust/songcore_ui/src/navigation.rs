//! `NavigationControllerUpdater.cpp`: shows the loading state while songs
//! refresh, then reselects the level, pack and scroll position.

use std::sync::Mutex;

use log::{error, info};
use quest_hook::libil2cpp::SafePtr;
use songcore_core::songs;
use songcore_core::util;

use crate::unity::{self, Obj};

const MUSIC_PACKS: i32 = 1;
const CUSTOM_SONGS: i32 = 2;

struct State {
    levels_model: unity::Safe,
    filtering: unity::Safe,
    collection_navigation: unity::Safe,
    collection_view: unity::Safe,
    subscriptions: [u64; 2],
}

static STATE: Mutex<Option<State>> = Mutex::new(None);

fn objects() -> Option<(Obj, Obj, Obj, Obj)> {
    let state = STATE.lock().expect("the navigation lock is never poisoned");
    let state = state.as_ref()?;
    Some((
        state.levels_model.as_weak(),
        state.filtering.as_weak(),
        state.collection_navigation.as_weak(),
        state.collection_view.as_weak(),
    ))
}

pub fn initialize(levels_model: Obj, filtering: Obj, collection_navigation: Obj, collection_view: Obj) {
    let (Some(levels_model), Some(filtering), Some(collection_navigation), Some(collection_view)) = (
        unity::safe(levels_model),
        unity::safe(filtering),
        unity::safe(collection_navigation),
        unity::safe(collection_view),
    ) else {
        error!("NavigationControllerUpdater is missing a dependency");
        return;
    };
    let subscriptions = [
        songs::SONGS_WILL_REFRESH.subscribe(|_| songcore_il2cpp::main_thread::schedule(songs_will_refresh)),
        songs::SONGS_LOADED.subscribe(|_| songcore_il2cpp::main_thread::schedule(songs_loaded)),
    ];
    *STATE.lock().expect("the navigation lock is never poisoned") = Some(State {
        levels_model,
        filtering,
        collection_navigation,
        collection_view,
        subscriptions,
    });
    if songs::are_songs_loaded() {
        songs_loaded();
    }
}

pub fn dispose() {
    if let Some(state) = STATE.lock().expect("the navigation lock is never poisoned").take() {
        songs::SONGS_WILL_REFRESH.unsubscribe(state.subscriptions[0]);
        songs::SONGS_LOADED.unsubscribe(state.subscriptions[1]);
    }
}

fn songs_will_refresh() {
    let Some((_, filtering, collection_navigation, _)) = objects() else {
        return;
    };
    // UpdateCustomSongs combines these packs, which are unset until the first
    // level selection.
    if unity::get(filtering, c"_ostBeatmapLevelPacks").is_null()
        || unity::get(filtering, c"_musicPacksBeatmapLevelPacks").is_null()
    {
        return;
    }
    unity::set(filtering, c"_customLevelPacks", Obj::null());
    unity::call_void(unity::get(filtering, c"_annotatedBeatmapLevelCollectionsViewController"), "ShowLoading", ());
    unity::call_void(collection_navigation, "ShowLoading", ());
    unity::call_void(filtering, "UpdateCustomSongs", ());
}

fn scroll_view(collection_view: Obj) -> (Obj, Obj) {
    let table_view = unity::get(collection_view, c"_levelCollectionTableView");
    let scroll_view = unity::get(unity::get(table_view, c"_tableView"), c"_scrollView");
    (table_view, scroll_view)
}

fn songs_loaded() {
    let Some((levels_model, filtering, _, collection_view)) = objects() else {
        return;
    };
    let (table_view, scroll) = scroll_view(collection_view);
    let level = unity::get(table_view, c"_selectedBeatmapLevel");
    let level_id = util::read_or_empty(util::cast(unity::get(level, c"levelID")));
    let mut scroll_position: f32 = unity::call(scroll, "get_position", ()).unwrap_or(0.0);

    let category: i32 = unity::call(filtering, "get_selectedLevelCategory", ()).unwrap_or(0);
    if category == MUSIC_PACKS || category == CUSTOM_SONGS {
        let pack: Obj = unity::call(filtering, "get_selectedBeatmapLevelPack", ()).unwrap_or_default();
        if !pack.is_null() {
            let pack_id = unity::get(pack, c"packID");
            let found: Obj = unity::call(levels_model, "GetLevelPack", (util::cast::<_, quest_hook::libil2cpp::Il2CppString>(pack_id), false))
                .unwrap_or_default();
            if found.is_null() {
                // Don't scroll back to the last position if the same pack
                // won't be reselected.
                scroll_position = 0.0;
            } else {
                unity::set(filtering, c"_levelPackIdToBeSelectedAfterPresent", pack_id);
            }
        }
    }

    // UpdateCustomSongs still runs a task; wait for it to finish.
    let filtering = SafePtr::new(filtering);
    let levels_model = SafePtr::new(levels_model);
    let collection_view = SafePtr::new(collection_view);
    songcore_il2cpp::main_thread::schedule_until(
        move || unity::get(filtering.as_weak(), c"_cancellationTokenSource").is_null(),
        move || {
            info!("Selecting level '{level_id}'");
            let level: Obj = unity::call(levels_model.as_weak(), "GetBeatmapLevel", (unity::string(&level_id), false))
                .unwrap_or_default();
            let (table_view, scroll) = scroll_view(collection_view.as_weak());
            if !level.is_null() && !table_view.is_null() {
                unity::call_void(table_view, "SelectLevel", (level,));
            }
            if !scroll.is_null() {
                unity::call_void(scroll, "ScrollTo", (scroll_position, false));
            }
        },
    );
}
