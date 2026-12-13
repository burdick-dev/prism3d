//! How a spool a printer describes is recognized as a catalog filament and color (#12), by the
//! same rules the catalog build matches its sources by (ADR 0016).
//!
//! Names are compared as sets of words: lower case, letters and digits only, British and American
//! spellings alike, and without the words that say nothing about the product, such as
//! "filament" or "1.75mm".

use std::collections::BTreeSet;

/// The words of a name, as they are compared.
pub type Words = BTreeSet<String>;

/// Words that appear in product names without telling one product from another.
const NOISE: [&str; 8] = [
    "filament", "1.75", "1.75mm", "2.85", "2.85mm", "mm", "1kg", "3d",
];

/// A whole word that is a filament diameter, such as "1.75" or "2.85mm". Only these keep their
/// point; any other point splits a word.
fn is_diameter(word: &str) -> bool {
    let word = word.to_ascii_lowercase();
    let number = word.strip_suffix("mm").unwrap_or(&word);
    number == "1.75" || number == "2.85"
}

/// A brand's name as it is compared: lower case, letters and digits only.
pub fn brand_key(name: &str) -> String {
    name.chars()
        .filter(char::is_ascii_alphanumeric)
        .map(|c| c.to_ascii_lowercase())
        .collect()
}

/// A product's name as it is compared: its words, sorted and joined by spaces, so "PLA Basic"
/// and "Basic PLA" are the same.
pub fn product_key(name: &str) -> String {
    let words: Words = split(name).collect();
    words.into_iter().collect::<Vec<_>>().join(" ")
}

/// The words of `text` as they are compared, such as a custom spool's material, product and colour
/// name together.
pub fn words(text: &str) -> Words {
    split(text).collect()
}

fn split(text: &str) -> impl Iterator<Item = String> {
    // A diameter such as "1.75mm" stays one word, so its point does not split it into "1" and
    // "75mm". Any other number keeps its parts: "11.75" is "11" and "75", never "1175".
    text.split(|c: char| !c.is_ascii_alphanumeric() && c != '+' && c != '.')
        .flat_map(|word| {
            if is_diameter(word) {
                vec![word]
            } else {
                word.split(['.', '+']).collect()
            }
            .into_iter()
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

/// Whether two words are a near miss of each other, as a typo makes them: both at least 4 letters
/// and one edit apart, a letter added, left out or changed, or two letters next to each other
/// swapped ("Gary" for "Gray"). Custom spool suggestions use it; the catalog build does not.
pub fn near_miss(a: &str, b: &str) -> bool {
    let (a, b): (Vec<char>, Vec<char>) = (a.chars().collect(), b.chars().collect());
    if a.len() < 4 || b.len() < 4 || a == b {
        return false;
    }
    let (long, short) = if a.len() >= b.len() {
        (&a, &b)
    } else {
        (&b, &a)
    };
    let first = long
        .iter()
        .zip(short.iter())
        .position(|(x, y)| x != y)
        .unwrap_or(short.len());
    match long.len() - short.len() {
        0 => {
            let swapped =
                long.get(first + 1) == short.get(first) && short.get(first + 1) == long.get(first);
            let rest = if swapped { first + 2 } else { first + 1 };
            long.get(rest..) == short.get(rest..)
        }
        1 => long.get(first + 1..) == short.get(first..),
        _ => false,
    }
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
