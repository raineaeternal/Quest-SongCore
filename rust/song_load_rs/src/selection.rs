//! What the song list selects when its levels changed.

/// Finds the level to select after the song list changed, so that the player stays where they were.
///
/// This is the selected level, or its new version if it was edited, because its ID contains the hash
/// of its files. If that is gone, it is the level that is now in its place.
///
/// For example, if the list was `A B C` with `B` selected, and `B` was deleted, this selects `C`.
///
/// # Arguments
///
/// `T` is a level ID. It is generic so that the caller can borrow the game's UTF-16 strings, which
/// saves converting every ID in the list.
///
/// - `before`: the old list, from top to bottom.
/// - `selected`: the level that was selected in it.
/// - `replaced_by`: the new version of `selected`, if its files changed.
/// - `after`: the new list, from top to bottom.
///
/// Returns an index into `after`, or `None` if it is empty or `selected` was in neither list.
pub fn index_to_select<T: PartialEq>(
    before: &[T],
    selected: T,
    replaced_by: Option<T>,
    after: &[T],
) -> Option<usize> {
    let last = after.len().checked_sub(1)?;
    let old_index = before.iter().position(|id| *id == selected);

    // An edited level has a new ID, so look for that one first.
    if let Some(wanted) = replaced_by
        && let Some(index) = after.iter().position(|id| *id == wanted)
    {
        return Some(index);
    }
    // The level may have moved, for example because one above it is gone.
    if let Some(index) = after.iter().position(|id| *id == selected) {
        return Some(index);
    }

    // The level is gone. Stay in the same place, or at the end if the list is now shorter.
    Some(old_index?.min(last))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One letter for each level.
    fn select(
        before: &str,
        selected: char,
        replaced_by: Option<char>,
        after: &str,
    ) -> Option<char> {
        let before: Vec<char> = before.chars().collect();
        let after: Vec<char> = after.chars().collect();
        let index = index_to_select(&before, selected, replaced_by, &after)?;
        Some(after[index])
    }

    #[test]
    fn keeps_the_selected_level() {
        assert_eq!(select("abc", 'b', None, "cab"), Some('b'));
        // Also if the old list did not have it.
        assert_eq!(select("", 'b', None, "abc"), Some('b'));
    }

    #[test]
    fn prefers_the_new_version() {
        assert_eq!(select("abc", 'b', Some('x'), "acx"), Some('x'));
        // Another list may not have the new version.
        assert_eq!(select("abc", 'b', Some('x'), "ac"), Some('c'));
    }

    #[test]
    fn stays_in_place_if_the_level_is_gone() {
        assert_eq!(select("abcd", 'b', None, "acd"), Some('c'));
        assert_eq!(select("abc", 'c', None, "ab"), Some('b'));
    }

    #[test]
    fn selects_nothing_without_a_place() {
        assert_eq!(select("abc", 'x', None, "abc"), None);
        assert_eq!(select("abc", 'b', None, ""), None);
    }
}
