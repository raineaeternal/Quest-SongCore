//! Keeps level packs and the song search usable for custom levels.

use bs_cordl::GlobalNamespace::{
    BeatmapLevel, BeatmapLevelPack, LevelFilteringNavigationController,
    SelectLevelCategoryViewController_LevelCategory as Category,
};
use log::{error, info};
use quest_hook::hook;
use quest_hook::libil2cpp::{Gc, Il2CppArray, Il2CppString};

pub fn install() {
    install!(create_filter_pack, keep_search_on_refresh,);
}

/// The game chokes on a filtered pack built from levels that repeat, so drop
/// the repeats first, sorted by pointer as the C++'s `std::set` did.
#[hook("", "BeatmapLevelPack", "CreateLevelPackForFiltering")]
fn create_filter_pack(levels: Gc<Il2CppArray<Gc<BeatmapLevel>>>) -> Gc<BeatmapLevelPack> {
    let Some(items) = levels.as_ref() else {
        return create_filter_pack.original(levels);
    };
    let mut unique: Vec<Gc<BeatmapLevel>> = items
        .as_slice()
        .iter()
        .copied()
        .filter(|level| !level.is_null())
        .collect();
    unique.sort_unstable_by_key(|level| level.get_pointer());
    unique.dedup_by(|a, b| a.get_pointer() == b.get_pointer());
    if unique.len() != items.len() {
        info!(
            "Filtered levels for uniqueness, had an array of size {}, now {}",
            items.len(),
            unique.len()
        );
    }
    create_filter_pack.original(Il2CppArray::new(unique))
}

/// The original rebuilds the custom songs list and resets the search with
/// it, so capture the filter first and re-apply it after.
#[hook(
    "",
    "LevelFilteringNavigationController",
    "UpdateSecondChildControllerContent"
)]
fn keep_search_on_refresh(this: &mut LevelFilteringNavigationController, level_category: Category) {
    let in_search = matches!(level_category, Category::All | Category::Favorites);
    let mut search_view = this._levelSearchViewController;

    // cancellationTokenSource is only non-null while UpdateCustomSongs runs.
    let mut search = None;
    if in_search && !this._cancellationTokenSource.is_null() && !search_view.is_null() {
        let mut filter = search_view._currentSearchFilter.clone();
        if filter.searchText.is_null() {
            filter.searchText = Il2CppString::new("");
        }
        search = Some(filter);
    }
    // Packs are not initialized yet, so their filters are not either.
    if in_search && this._allBeatmapLevelPacks.is_null() && !search_view.is_null() {
        let favorites = matches!(level_category, Category::Favorites);
        if let Err(error) = search_view.ResetAllFilterSettings(favorites) {
            error!("ResetAllFilterSettings threw: {error:?}");
        }
    }

    keep_search_on_refresh.original(this, level_category);

    if let Some(filter) = &mut search
        && let Err(error) = search_view.Refresh_ByRef1(filter.into())
    {
        error!("Refresh threw: {error:?}");
    }
}
