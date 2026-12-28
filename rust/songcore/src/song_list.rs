//! Shows changed levels in the menu's song list, and keeps its position and selection.

use std::sync::atomic::AtomicU64;
use std::sync::atomic::Ordering::Relaxed;
use std::time::{Duration, Instant};

use anyhow::Result;
use bs_cordl::GlobalNamespace::{
    BeatmapLevel, BeatmapLevelsModel, LevelCollectionTableView, LevelCollectionViewController,
    LevelFilteringNavigationController, SelectLevelCategoryViewController_LevelCategory as Category,
};
use bs_cordl::HMUI::ScrollView;
use bs_cordl::System::Collections::Generic::{IReadOnlyCollection_1, IReadOnlyList_1};
use lapiz_rs::coroutine::yield_now;
use log::{error, info};
use quest_hook::libil2cpp::{
    Gc, GcTracked, Il2CppObject, Il2CppString, NonNullGc, SafePtr, unsafe_impl_reference_type,
};
use song_load_rs::{Refreshed, index_to_select};

use crate::beatmap::GameLevel;
use crate::runtime::assert_main_thread;
use crate::songs::{CustomLevel, RuntimeSongLoader, SongLoader};
use crate::utils::ExceptionText;

/// How long to wait for the list after everything that fills it is done.
const LIST_TIMEOUT: Duration = Duration::from_secs(2);

type LevelList = IReadOnlyList_1<Gc<BeatmapLevel>>;

/// The C++ custom type that Zenject makes in the Menu container, as declared in
/// `cpp/include/SongLoader/NavigationControllerUpdater.hpp`. Its methods call these.
#[repr(C)]
pub struct NavigationControllerUpdater {
    object: Il2CppObject,
    model: Gc<BeatmapLevelsModel>,
    navigation: Gc<LevelFilteringNavigationController>,
    collection: Gc<LevelCollectionViewController>,
    loader: Gc<RuntimeSongLoader>,
    library_changed: u64,
    /// Only the newest change may update the selection.
    changes: AtomicU64,
}
unsafe_impl_reference_type!(in quest_hook::libil2cpp for NavigationControllerUpdater.object => "SongCore::SongLoader"."NavigationControllerUpdater");

// The C++ asserts the same.
const _: () = assert!(size_of::<NavigationControllerUpdater>() == 64);

/// What the list showed before a change.
struct Shown {
    levels: Option<SafePtr<LevelList>>,
    /// The ID of the selected level, in UTF-16 as the game has it.
    selected: Option<Vec<u16>>,
    /// The ID of the level that replaced it, if its files changed, because then its ID did too.
    replaced_by: Option<Vec<u16>>,
    /// `None` if the list will not show the same pack.
    scroll_position: Option<f32>,
}

impl NavigationControllerUpdater {
    /// Zenject's `Initialize`, on the main thread.
    pub fn initialize(mut this: NonNullGc<Self>) {
        let Some(songs) = SongLoader::of(this.loader) else {
            return;
        };
        let updater = SafePtr::new(this);
        this.library_changed = songs.events.library_changed.subscribe(move |change| {
            if let Err(error) = Self::update(&updater, change) {
                error!("Cannot update the song list: {error:#}");
            }
        });
    }

    /// Zenject's `Dispose`, on the main thread.
    pub fn dispose(&self) {
        if let Some(songs) = SongLoader::of(self.loader) {
            songs.events.library_changed.unsubscribe(self.library_changed);
        }
        self.changes.fetch_add(1, Relaxed);
    }

    /// Makes the game fill the list again, and then selects a level in it.
    fn update(this: &SafePtr<Self>, change: &Refreshed<CustomLevel>) -> Result<()> {
        // Changes the menu.
        assert_main_thread();
        let mut navigation = this.navigation;
        if !navigation.is_awake() {
            return Ok(());
        }
        // UpdateCustomSongs combines these packs, which are unset until the first level selection.
        // That asks for the custom packs by itself.
        if navigation._ostBeatmapLevelPacks.is_null() || navigation._musicPacksBeatmapLevelPacks.is_null() {
            return Ok(());
        }

        // The list still shows the levels from before the change.
        let mut before = this.shown(change)?;
        let category = navigation.get_selectedLevelCategory().exception_text()?;
        if matches!(category, Category::MusicPacks | Category::CustomSongs) {
            let pack = navigation.get_selectedBeatmapLevelPack().exception_text()?;
            if let Some(pack) = pack.as_ref() {
                let mut model = this.model;
                if model.GetLevelPack(pack.packID, false).exception_text()?.is_null() {
                    before.scroll_position = None;
                } else {
                    set_field!(navigation._levelPackIdToBeSelectedAfterPresent = pack.packID);
                }
            }
        }
        navigation._customLevelPacks = Gc::null();
        navigation.UpdateCustomSongs().exception_text()?;

        let Some(songs) = SongLoader::of(this.loader) else {
            return Ok(());
        };
        let id = this.changes.fetch_add(1, Relaxed) + 1;
        let this = this.clone();
        // Not awaited: a newer change or the end of the menu stops it.
        drop(songs.main.spawn(async move {
            if Self::is_replaced_after(&this, id, &before).await
                && let Err(error) = this.select(&before)
            {
                error!("Cannot select a level in the song list: {error:#}");
            }
        }));
        Ok(())
    }

    fn shown(&self, change: &Refreshed<CustomLevel>) -> Result<Shown> {
        let mut shown = Shown { levels: None, selected: None, replaced_by: None, scroll_position: None };
        let Some(table) = self.table() else {
            return Ok(shown);
        };
        shown.levels = table._beatmapLevels.as_nonnull().map(SafePtr::new);
        shown.selected = level_id(table._selectedBeatmapLevel);
        shown.replaced_by = find_replacement(table._selectedBeatmapLevel, change);
        if let Some(mut scroll_view) = scroll_view(table) {
            shown.scroll_position = Some(scroll_view.get_position().exception_text()?);
        }
        Ok(shown)
    }

    /// Waits until the list has other levels than `before`. `false` if it does not get any, or if
    /// there was a change after `id`.
    ///
    /// UpdateCustomSongs starts an async method, and the search fills the list even later, in one of
    /// its own.
    async fn is_replaced_after(this: &SafePtr<Self>, id: u64, before: &Shown) -> bool {
        // Reads the menu, and only there does `yield_now` wait for the next frame.
        assert_main_thread();
        let mut idle_since = None;
        while this.changes.load(Relaxed) == id && this.navigation.is_awake() {
            if this.is_filling() {
                idle_since = None;
            } else if this.is_replaced(before) {
                return true;
            } else if idle_since.get_or_insert_with(Instant::now).elapsed() > LIST_TIMEOUT {
                // It may not be filled at all, for example when it is not showing.
                return false;
            }
            yield_now().await;
        }
        false
    }

    /// `navigation` is awake.
    fn is_filling(&self) -> bool {
        let search = self.navigation._levelSearchViewController;
        !self.navigation._cancellationTokenSource.is_null()
            || search.is_awake() && !search._cancellationTokenSource.is_null()
    }

    fn is_replaced(&self, before: &Shown) -> bool {
        let levels = self.table().map(|table| table._beatmapLevels).unwrap_or_default();
        let old = before.levels.as_ref().map(SafePtr::as_gc).unwrap_or_default();
        !levels.is_null() && levels != old
    }

    fn select(&self, before: &Shown) -> Result<()> {
        let Some(mut table) = self.table() else {
            return Ok(());
        };
        if let Some(selected) = &before.selected {
            let old = before.levels.as_ref().map(SafePtr::as_gc).unwrap_or_default();
            // The lists keep the levels alive.
            let old = levels_in(old)?;
            let new = levels_in(table._beatmapLevels)?;
            let replaced_by = before.replaced_by.as_deref();
            let index = index_to_select(&ids(&old), selected.as_slice(), replaced_by, &ids(&new));
            if let Some(index) = index {
                let level = new[index];
                info!("Selecting level '{}'", level.levelID.to_string_lossy());
                table.SelectLevel(level.as_gc()).exception_text()?;
            }
        }
        if let Some(position) = before.scroll_position
            && let Some(mut scroll_view) = scroll_view(table)
        {
            scroll_view.ScrollTo(position, false).exception_text()?;
        }
        Ok(())
    }

    /// `None` if the menu is gone.
    fn table(&self) -> Option<NonNullGc<LevelCollectionTableView>> {
        if !self.collection.is_awake() {
            return None;
        }
        self.collection._levelCollectionTableView.as_nonnull().filter(NonNullGc::is_awake)
    }
}

/// `table` is awake.
fn scroll_view(table: NonNullGc<LevelCollectionTableView>) -> Option<NonNullGc<ScrollView>> {
    let view = table._tableView;
    if !view.is_awake() {
        return None;
    }
    view._scrollView.as_nonnull().filter(NonNullGc::is_awake)
}

/// The ID of the new version of `selected`, if its files changed.
fn find_replacement(selected: Gc<BeatmapLevel>, change: &Refreshed<CustomLevel>) -> Option<Vec<u16>> {
    let selected = GameLevel::of(selected);
    if selected.is_null() {
        return None;
    }
    let removed = change.removed.iter().find(|level| level.object.as_gc() == selected)?;
    let now = change.library.loaded_from(&removed.path)?;
    Some(now.id.encode_utf16().collect())
}

/// Those with an ID. An empty list for null.
fn levels_in(mut list: Gc<LevelList>) -> Result<Vec<NonNullGc<BeatmapLevel>>> {
    let mut levels = Vec::new();
    if list.is_null() {
        return Ok(levels);
    }
    let count = list.cast::<IReadOnlyCollection_1<Gc<BeatmapLevel>>>()?.get_Count().exception_text()?;
    for index in 0..count {
        let level = list.get_Item(index).exception_text()?;
        if let Some(level) = level.as_nonnull()
            && !level.levelID.is_null()
        {
            levels.push(level);
        }
    }
    Ok(levels)
}

fn ids(levels: &[NonNullGc<BeatmapLevel>]) -> Vec<&[u16]> {
    levels.iter().map(|level| level.levelID.as_ref().map_or(&[][..], Il2CppString::as_utf16)).collect()
}

fn level_id(level: Gc<BeatmapLevel>) -> Option<Vec<u16>> {
    Some(level.as_ref()?.levelID.as_ref()?.as_utf16().to_vec())
}
