//! The colors in an Info.dat.

use smallvec::SmallVec;

/// Laid out as `UnityEngine.Color`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Color {
    pub r: f32,
    pub g: f32,
    pub b: f32,
    pub a: f32,
}

impl Color {
    pub const BLACK: Color = Color::opaque(0.0, 0.0, 0.0);
    pub const WHITE: Color = Color::opaque(1.0, 1.0, 1.0);

    pub const fn opaque(r: f32, g: f32, b: f32) -> Self {
        Color { r, g, b, a: 1.0 }
    }

    /// A V4 color: `RGB`, `RGBA`, `RRGGBB` or `RRGGBBAA`, with or without a
    /// leading `#`. Anything else is black, as in the game.
    pub fn from_hex(text: &str) -> Self {
        let hex = text.strip_prefix('#').unwrap_or(text).trim_end_matches(' ');
        let digits: Option<SmallVec<[u32; 8]>> = hex.chars().map(|c| c.to_digit(16)).collect();
        let channels: SmallVec<[u32; 4]> = match digits {
            Some(digits) if matches!(digits.len(), 3 | 4) => {
                digits.iter().map(|digit| digit * 17).collect()
            }
            Some(digits) if matches!(digits.len(), 6 | 8) => digits
                .chunks(2)
                .map(|pair| pair[0] * 16 + pair[1])
                .collect(),
            _ => return Color::BLACK,
        };
        let channel = |index: usize| channels.get(index).map(|&value| value as f32 / 255.0);
        Color {
            r: channel(0).unwrap_or(0.0),
            g: channel(1).unwrap_or(0.0),
            b: channel(2).unwrap_or(0.0),
            a: channel(3).unwrap_or(1.0),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_every_length() {
        let expected = Color::opaque(1.0, 0.0, 136.0 / 255.0);
        for text in ["#F08", "f08", "#f08f", "#FF0088", "FF0088FF", "#ff0088  "] {
            assert_eq!(Color::from_hex(text), expected, "{text}");
        }
        assert_eq!(Color::from_hex("#FF008800"), Color { a: 0.0, ..expected });
        assert_eq!(Color::from_hex("#0008").a, 136.0 / 255.0);
    }

    #[test]
    fn anything_else_is_black() {
        for text in [
            "",
            "#",
            "#12",
            "#12345",
            "#1234567",
            "#123456789",
            "red",
            "#+12345",
            "é",
        ] {
            assert_eq!(Color::from_hex(text), Color::BLACK, "{text}");
        }
    }
}
