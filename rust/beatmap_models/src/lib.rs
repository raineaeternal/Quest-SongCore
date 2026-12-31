//! Serde models of an Info.dat: [`v2`] is for V2 and V3 maps, which share a
//! format, and [`v4`] for V4 maps. Only what SongCore uses is modelled.
//!
//! Many tools write these files, so the models are as lenient as the game. A
//! member that is missing, null or has the wrong type is its default, and an
//! array leaves such items out.

pub mod v2;
pub mod v4;

use serde::de::IgnoredAny;
use serde::{Deserialize, Deserializer};
use serde_json::Value;

/// A name that is none of these does not deserialize.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq, Hash)]
pub enum Difficulty {
    Easy,
    Normal,
    Hard,
    Expert,
    #[serde(alias = "Expert+")]
    ExpertPlus,
}

/// A color that a mapper chose for SongCore. An absent channel is 1. Laid out as `UnityEngine.Color`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Deserialize, PartialEq)]
#[serde(default)]
pub struct CustomColor {
    pub r: f32,
    pub g: f32,
    pub b: f32,
    pub a: f32,
}

impl Default for CustomColor {
    fn default() -> Self {
        CustomColor {
            r: 1.0,
            g: 1.0,
            b: 1.0,
            a: 1.0,
        }
    }
}

#[derive(Deserialize)]
#[serde(untagged)]
enum Maybe<T> {
    Valid(T),
    Invalid(IgnoredAny),
}

impl<T> Maybe<T> {
    fn valid(self) -> Option<T> {
        match self {
            Maybe::Valid(value) => Some(value),
            Maybe::Invalid(_) => None,
        }
    }
}

/// The default for an invalid value.
fn lenient<'de, D: Deserializer<'de>, T: Deserialize<'de> + Default>(
    deserializer: D,
) -> Result<T, D::Error> {
    Ok(Maybe::deserialize(deserializer)?.valid().unwrap_or_default())
}

/// Leaves out invalid items.
fn lenient_list<'de, D: Deserializer<'de>, T: Deserialize<'de>>(
    deserializer: D,
) -> Result<Vec<T>, D::Error> {
    let items: Vec<Maybe<T>> = lenient(deserializer)?;
    Ok(items.into_iter().filter_map(Maybe::valid).collect())
}

/// Through a [`Value`], because some files repeat a key. The last one counts.
fn from_json<T: for<'de> Deserialize<'de>>(json: &str) -> serde_json::Result<T> {
    // Some editors write a byte order mark, which is not JSON.
    let json: Value = serde_json::from_str(json.trim_start_matches('\u{feff}'))?;
    T::deserialize(json)
}
