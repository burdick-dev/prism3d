//! Finding the catalog color of a spool a printer reports in a slot (#12), so Add a spool can
//! open filled in from it. A printer names the spool's brand, product and color as its tag
//! records them, such as Bambu Lab, "PLA Basic" and `#FF6A13`.

use super::Catalog;
use super::Color;
use super::Filament;
use super::matching::CLOSE;
use super::matching::brand_key;
use super::matching::distance;
use super::matching::words;

impl Catalog {
    /// The color of `brand`'s `product` nearest to `hex`, or `None` when the catalog has no such
    /// filament or none of its colors is close. The product's name is compared by its words, so
    /// "PLA Basic" finds "Basic PLA" too.
    pub fn slot_color(&self, brand: &str, product: &str, hex: &str) -> Option<(&Filament, &Color)> {
        let brand = brand_key(brand);
        let wanted = words(&[product], "");
        self.filaments
            .iter()
            .filter(|filament| brand_key(&filament.brand.name) == brand)
            .filter(|filament| words(&[&filament.name], "") == wanted)
            .flat_map(|filament| filament.colors.iter().map(move |color| (filament, color)))
            .filter_map(|(filament, color)| {
                let apart = distance(color.hex.as_deref()?, hex)?;
                (apart < CLOSE).then_some((apart, filament, color))
            })
            .min_by_key(|(apart, _, _)| *apart)
            .map(|(_, filament, color)| (filament, color))
    }
}
