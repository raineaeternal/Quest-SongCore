//! The hex colors in V4 color schemes.

use smallvec::SmallVec;

pub type Rgba = [f32; 4];

const BLACK: Rgba = [0.0, 0.0, 0.0, 1.0];

/// `RGB`, `RGBA`, `RRGGBB` or `RRGGBBAA`, with or without a leading `#`.
/// Anything else is black, as in the game.
pub fn parse(text: &str) -> Rgba {
    let hex = text.strip_prefix('#').unwrap_or(text).trim_end_matches(' ');
    let digits: Option<SmallVec<[u32; 8]>> = hex.chars().map(|c| c.to_digit(16)).collect();
    let channels: SmallVec<[u32; 4]> = match digits {
        Some(digits) if matches!(digits.len(), 3 | 4) => digits.iter().map(|d| d * 17).collect(),
        Some(digits) if matches!(digits.len(), 6 | 8) => digits
            .chunks(2)
            .map(|pair| pair[0] * 16 + pair[1])
            .collect(),
        _ => return BLACK,
    };
    let mut color = BLACK;
    for (out, channel) in color.iter_mut().zip(channels) {
        *out = channel as f32 / 255.0;
    }
    color
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_every_length() {
        let expected = [1.0, 0.0, 136.0 / 255.0, 1.0];
        for text in ["#F08", "f08", "#f08f", "#FF0088", "FF0088FF", "#ff0088  "] {
            assert_eq!(parse(text), expected, "{text}");
        }
        assert_eq!(parse("#FF008800"), [1.0, 0.0, 136.0 / 255.0, 0.0]);
        assert_eq!(parse("#0008")[3], 136.0 / 255.0);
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
            assert_eq!(parse(text), BLACK, "{text}");
        }
    }
}
