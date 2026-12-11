//! How an entry in one catalog is recognized as a brand, filament or color in another (ADR 0016).
//!
//! Names are compared as sets of words: lower case, letters and digits only, British and American
//! spellings alike, and without the words that say nothing about the product, such as
//! "filament" or "1.75mm". The brand's own words are left out too, since the brand is matched
//! first.

use std::collections::BTreeSet;

/// The words of a name, as they are compared.
pub type Words = BTreeSet<String>;

/// Words that appear in product names without telling one product from another.
const NOISE: [&str; 8] = [
    "filament", "175", "175mm", "285", "285mm", "mm", "1kg", "3d",
];

/// A brand's name as it is compared: lower case, letters and digits only.
pub fn brand_key(name: &str) -> String {
    name.chars()
        .filter(char::is_ascii_alphanumeric)
        .map(|c| c.to_ascii_lowercase())
        .collect()
}

/// The words of every part given, without `brand`'s own words.
pub fn words(parts: &[&str], brand: &str) -> Words {
    let brand: Words = split(brand).collect();
    parts
        .iter()
        .flat_map(|part| split(part))
        .filter(|word| !brand.contains(word))
        .collect()
}

fn split(text: &str) -> impl Iterator<Item = String> {
    // A diameter such as "1.75mm" is one word, so the point does not split it into "1" and "75mm".
    let text = text.replace("1.75", "175").replace("2.85", "285");
    text.split(|c: char| !c.is_ascii_alphanumeric() && c != '+')
        .flat_map(|word| {
            word.split('+')
                .chain((word.contains('+')).then_some("plus"))
        })
        .filter(|word| !word.is_empty())
        .map(|word| match word.to_ascii_lowercase().as_str() {
            "grey" => "gray".to_string(),
            "colour" => "color".to_string(),
            other => other.to_string(),
        })
        .filter(|word| !NOISE.contains(&word.as_str()))
        .collect::<Vec<_>>()
        .into_iter()
}

/// How far apart two hexes are: the sum of the three channels' differences, 0 to 765. `None`
/// when either is not a hex.
pub fn distance(a: &str, b: &str) -> Option<u32> {
    let (a, b) = (channels(a)?, channels(b)?);
    Some(a.iter().zip(b).map(|(x, y)| u32::from(x.abs_diff(y))).sum())
}

/// Hexes closer than this are the same color for matching.
pub const CLOSE: u32 = 60;

fn channels(hex: &str) -> Option<[u8; 3]> {
    let hex = hex.trim_start_matches('#');
    let channel = |at: usize| u8::from_str_radix(hex.get(at..at + 2)?, 16).ok();
    Some([channel(0)?, channel(2)?, channel(4)?])
}

/// A hex as the catalog shows it, `#RRGGBB`, from `rrggbb`, `#rrggbb` or `#rrggbbaa`.
pub fn hex(text: &str) -> Option<String> {
    let [r, g, b] = channels(text)?;
    Some(format!("#{r:02X}{g:02X}{b:02X}"))
}
