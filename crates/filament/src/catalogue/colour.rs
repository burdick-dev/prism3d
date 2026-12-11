//! Colour families: the broad colours a person picks from in the catalogue's colour filter. A
//! colour belongs to one family, worked out from its hex.

use serde::Deserialize;
use serde::Serialize;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Family {
    Red,
    Orange,
    Yellow,
    Green,
    Blue,
    Purple,
    Black,
    White,
    Grey,
}

impl Family {
    /// In the order the colour filter shows them.
    pub const ALL: [Self; 9] = [
        Self::Red,
        Self::Orange,
        Self::Yellow,
        Self::Green,
        Self::Blue,
        Self::Purple,
        Self::Black,
        Self::White,
        Self::Grey,
    ];

    /// The family of a `#RRGGBB` colour, or `None` when it is not one.
    pub fn of(hex: &str) -> Option<Self> {
        let (hue, chroma, lightness) = measure(hex)?;
        if lightness < 0.18 {
            return Some(Self::Black);
        }
        if lightness > 0.85 && chroma < 0.12 {
            return Some(Self::White);
        }
        if chroma < 0.08 {
            return Some(Self::Grey);
        }
        Some(match hue {
            h if !(15.0..345.0).contains(&h) => Self::Red,
            h if h < 40.0 => Self::Orange,
            h if h < 70.0 => Self::Yellow,
            h if h < 170.0 => Self::Green,
            h if h < 260.0 => Self::Blue,
            _ => Self::Purple,
        })
    }
}

/// Hue in degrees, then chroma (how far the colour is from grey) and lightness from 0 to 1.
fn measure(hex: &str) -> Option<(f64, f64, f64)> {
    let digits = hex.strip_prefix('#').filter(|digits| digits.len() == 6)?;
    let channel = |at: usize| {
        u8::from_str_radix(digits.get(at..at + 2)?, 16)
            .ok()
            .map(|value| f64::from(value) / 255.0)
    };
    let (red, green, blue) = (channel(0)?, channel(2)?, channel(4)?);
    let high = red.max(green).max(blue);
    let low = red.min(green).min(blue);
    let lightness = (high + low) / 2.0;
    let spread = high - low;
    if spread == 0.0 {
        return Some((0.0, 0.0, lightness));
    }
    let sector = if high == red {
        ((green - blue) / spread).rem_euclid(6.0)
    } else if high == green {
        (blue - red) / spread + 2.0
    } else {
        (red - green) / spread + 4.0
    };
    Some((sector * 60.0, spread, lightness))
}

#[cfg(test)]
mod tests {
    use super::Family;

    #[test]
    fn names_the_family_a_person_would_pick() {
        let cases = [
            ("#E53935", Family::Red),
            ("#FF6A13", Family::Orange),
            ("#FDD835", Family::Yellow),
            ("#00AE42", Family::Green),
            ("#8BD8C5", Family::Green),
            ("#0A5BD6", Family::Blue),
            ("#5AABB1", Family::Blue),
            ("#7B3FBF", Family::Purple),
            ("#F06292", Family::Purple),
            ("#000000", Family::Black),
            ("#1A1A1A", Family::Black),
            ("#FFFFFF", Family::White),
            ("#F5F0E6", Family::White),
            ("#8A8A8A", Family::Grey),
            ("#5A3825", Family::Orange),
        ];
        for (hex, family) in cases {
            assert_eq!(Family::of(hex), Some(family), "{hex}");
        }
    }

    #[test]
    fn a_hex_that_is_not_one_has_no_family() {
        for hex in ["", "#FFF", "000000", "#GG0000", "#12345678"] {
            assert_eq!(Family::of(hex), None, "{hex}");
        }
    }
}
