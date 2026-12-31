//! The song loading of three versions behind the same interface, and levels to load.

pub mod fixture;
mod loader;
pub mod scenario;
mod sync;

pub use loader::{Async, Loader, Original, Raine, Summary};
