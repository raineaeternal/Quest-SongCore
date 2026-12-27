//! The game's levels, level packs, repositories and the model that has them, with methods for what
//! SongCore does to them.
//!
//! Each type is the class from `bs_cordl` under a name of our own, because Rust only allows methods
//! on our own types. It is the same object, so a `Gc`, `NonNullGc` or `SafePtr` can hold it, and the
//! game's fields and methods still work on it. `of` makes one from the `bs_cordl` type, and
//! `type_cast` goes back.
//!
//! How they fit together:
//!
//! ```text
//! LevelsModel             where the game looks up everything
//! └─ LevelsRepository     the packs that the menu shows, and dictionaries to find them by ID
//!    └─ LevelPack         one cover in the menu, such as "Custom Levels"
//!       └─ GameLevel      one song in the list
//! ```
//!
//! These only change the game's objects. `songs` decides which levels and packs there are, and
//! `songs/packs.rs` puts them in here after a refresh.

/// Declares a wrapper of the game's class `$game`, which has no namespace.
macro_rules! game_class {
    ($(#[$attribute:meta])* $name:ident => $game:ident, $class:literal) => {
        $(#[$attribute])*
        #[repr(transparent)]
        pub struct $name {
            object: $game,
        }
        ::quest_hook::libil2cpp::unsafe_impl_reference_type!(in quest_hook::libil2cpp for $name.object => "" . $class);

        impl $name {
            /// The same object. Null stays null.
            pub fn of(object: ::quest_hook::libil2cpp::Gc<$game>) -> ::quest_hook::libil2cpp::Gc<Self> {
                object.get_pointer().cast::<Self>().into()
            }
        }

        impl ::std::ops::Deref for $name {
            type Target = $game;

            fn deref(&self) -> &$game {
                &self.object
            }
        }

        impl ::std::ops::DerefMut for $name {
            fn deref_mut(&mut self) -> &mut $game {
                &mut self.object
            }
        }

        /// For `type_cast`, back to the game's type.
        impl AsMut<$game> for $name {
            fn as_mut(&mut self) -> &mut $game {
                &mut self.object
            }
        }
    };
}

mod level;
mod model;
mod pack;
mod repository;

pub use level::GameLevel;
pub use model::LevelsModel;
pub use pack::{LevelPack, PackLevels};
pub use repository::LevelsRepository;
