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
}

#[cfg(test)]
mod tests {
    use super::Family;

    #[test]
    fn each_family_is_named_as_the_catalog_and_the_app_name_it() {
        for family in Family::ALL {
            let json = serde_json::to_value(family).expect("json");
            assert_eq!(json, family.id());
        }
    }
}
