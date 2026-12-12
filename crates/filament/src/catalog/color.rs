//! Color families: the broad colors a person picks from in the catalog's color filter. The catalog
//! names each color's families, from its hexes, in its `families` column.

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
    Gray,
}

impl Family {
    /// In the order the color filter shows them.
    pub const ALL: [Self; 9] = [
        Self::Red,
        Self::Orange,
        Self::Yellow,
        Self::Green,
        Self::Blue,
        Self::Purple,
        Self::Black,
        Self::White,
        Self::Gray,
    ];

    /// The name the catalog's `families` column gives this family.
    pub fn id(self) -> &'static str {
        match self {
            Self::Red => "red",
            Self::Orange => "orange",
            Self::Yellow => "yellow",
            Self::Green => "green",
            Self::Blue => "blue",
            Self::Purple => "purple",
            Self::Black => "black",
            Self::White => "white",
            Self::Gray => "gray",
        }
    }

    /// The family as a person reads it in a sentence's first word, such as "Orange".
    pub fn name(self) -> &'static str {
        match self {
            Self::Red => "Red",
            Self::Orange => "Orange",
            Self::Yellow => "Yellow",
            Self::Green => "Green",
            Self::Blue => "Blue",
            Self::Purple => "Purple",
            Self::Black => "Black",
            Self::White => "White",
            Self::Gray => "Gray",
        }
    }

    /// The family a `#RRGGBB` color reads as, by its lightness, saturation and hue, for naming a
    /// color the catalog does not have; `None` when it is not a hex.
    pub fn of_hex(hex: &str) -> Option<Self> {
        let hex = hex.trim_start_matches('#');
        let channel = |at: usize| {
            u8::from_str_radix(hex.get(at..at + 2)?, 16)
                .ok()
                .map(|value| f64::from(value) / 255.0)
        };
        let (r, g, b) = (channel(0)?, channel(2)?, channel(4)?);
        let max = r.max(g).max(b);
        let min = r.min(g).min(b);
        let lightness = f64::midpoint(max, min);
        let spread = max - min;
        if max < 0.2 {
            return Some(Self::Black);
        }
        if spread < 0.12 || lightness > 0.93 {
            return Some(if lightness > 0.85 {
                Self::White
            } else {
                Self::Gray
            });
        }
        let hue = if (max - r).abs() < f64::EPSILON {
            60.0 * ((g - b) / spread).rem_euclid(6.0)
        } else if (max - g).abs() < f64::EPSILON {
            60.0 * ((b - r) / spread + 2.0)
        } else {
            60.0 * ((r - g) / spread + 4.0)
        };
        Some(match hue {
            h if !(15.0..330.0).contains(&h) => Self::Red,
            h if h < 45.0 => Self::Orange,
            h if h < 70.0 => Self::Yellow,
            h if h < 165.0 => Self::Green,
            h if h < 255.0 => Self::Blue,
            _ => Self::Purple,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::Family;

    #[test]
    fn a_hex_reads_as_the_family_a_person_would_name() {
        let named = [
            "#FF8000", "#FF6A13", "#E00000", "#F5D000", "#00AE42", "#0A5CD5", "#7B2D8E", "#101010",
            "#FFFFFF", "#8E9089",
        ]
        .map(|hex| Family::of_hex(hex).map(Family::name));
        assert_eq!(
            named.map(Option::unwrap_or_default),
            [
                "Orange", "Orange", "Red", "Yellow", "Green", "Blue", "Purple", "Black", "White",
                "Gray"
            ]
        );
        assert_eq!(Family::of_hex("orange"), None);
    }

    #[test]
    fn each_family_is_named_as_the_catalog_and_the_app_name_it() {
        for family in Family::ALL {
            let json = serde_json::to_value(family).expect("json");
            assert_eq!(json, family.id());
        }
    }
}
