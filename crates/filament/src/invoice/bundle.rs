//! A bundle as stores name it, such as `Prusament ASA Color Bundle 5+1 FREE`: several spools whose
//! colors the line does not name. The name may say how many spools: `5+1` is 6, `4-pack` or
//! `4 pack` is 4, and `x3` or `3x` is 3.

use super::MAX_QUANTITY;

/// Whether `name` is a bundle's: it has the word `bundle`.
pub fn is_bundle(name: &str) -> bool {
    name.split_whitespace()
        .any(|word| word.eq_ignore_ascii_case("bundle"))
}

/// The spools a bundle's `name` says it holds, 1 to [`MAX_QUANTITY`]; `None` when it does not say.
pub fn spools(name: &str) -> Option<u32> {
    let words: Vec<String> = name.split_whitespace().map(str::to_lowercase).collect();
    words
        .iter()
        .enumerate()
        .find_map(|(at, word)| {
            plus(word)
                .or_else(|| pack(word, words.get(at + 1).map(String::as_str)))
                .or_else(|| times(word))
        })
        .filter(|spools| (1..=MAX_QUANTITY).contains(spools))
}

/// The product a bundle's `name` is of: its words before `bundle`, without `color`, so
/// `ASA Color Bundle 5+1 FREE` is `ASA`.
pub fn product(name: &str) -> String {
    name.split_whitespace()
        .take_while(|word| !word.eq_ignore_ascii_case("bundle"))
        .filter(|word| !["color", "colour"].contains(&word.to_lowercase().as_str()))
        .collect::<Vec<_>>()
        .join(" ")
}

/// `5+1` as 6.
fn plus(word: &str) -> Option<u32> {
    let (paid, free) = word.split_once('+')?;
    paid.parse::<u32>().ok()?.checked_add(free.parse().ok()?)
}

/// `4-pack`, or `4` before `pack`, as 4.
fn pack(word: &str, next: Option<&str>) -> Option<u32> {
    let number = match word.strip_suffix("-pack") {
        Some(number) => number,
        None => next.filter(|next| *next == "pack").map(|_| word)?,
    };
    number.parse().ok()
}

/// `x3`, `3x` or `×3` as 3.
fn times(word: &str) -> Option<u32> {
    word.strip_prefix(['x', '×'])
        .or_else(|| word.strip_suffix(['x', '×']))?
        .parse()
        .ok()
}

#[cfg(test)]
mod tests {
    use super::is_bundle;
    use super::product;
    use super::spools;

    #[test]
    fn a_bundle_names_its_spools_in_any_of_the_ways_stores_write_them() {
        assert!(is_bundle("ASA Color Bundle 5+1 FREE"));
        assert!(!is_bundle("ASA Natural 800g (NFC)"));
        for (name, count) in [
            ("ASA Color Bundle 5+1 FREE", Some(6)),
            ("PLA Bundle 4-pack", Some(4)),
            ("PLA Bundle 4 Pack", Some(4)),
            ("PETG Bundle x3", Some(3)),
            ("PETG Bundle 3x", Some(3)),
            ("PETG Bundle ×2", Some(2)),
            ("PLA+ Starter Bundle", None),
            ("PLA Bundle 0x", None),
            ("PLA Bundle 4294967295+1", None),
            ("PLA Bundle 10000-pack", None),
        ] {
            assert_eq!(spools(name), count, "{name}");
        }
    }

    #[test]
    fn a_bundle_is_of_the_product_before_the_word_bundle() {
        assert_eq!(product("ASA Color Bundle 5+1 FREE"), "ASA");
        assert_eq!(product("PC Blend Colour Bundle"), "PC Blend");
    }
}
