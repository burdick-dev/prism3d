//! A filament variant as stores write it: a color with the maker's code, how it is sold, and its
//! weight, such as `Titan Gray (31101) / Refill / 1 kg` or `White(35100) / Filament with spool /
//! 1kg`.

use std::str::FromStr;

use rust_decimal::Decimal;

use super::Filament;
use crate::spool::BoughtAs;

/// The filament `brand`'s `product` in `variant` is, when the variant names a color, how it is
/// sold and a weight. `None` for anything else, such as a nozzle's `0.4 mm`.
pub fn filament(brand: &str, product: &str, variant: &str) -> Option<Filament> {
    let parts: Vec<&str> = variant.split('/').map(str::trim).collect();
    let [color, sold, weight] = parts.as_slice() else {
        return None;
    };
    let (color, code) = color_and_code(color)?;
    Some(Filament {
        brand: brand.to_string(),
        product: product.trim().to_string(),
        color: Some(color),
        code,
        bought_as: bought_as(sold)?,
        net_grams: Some(grams(weight)?),
        pack: Some(1),
        bundle: false,
    })
}

/// `Titan Gray (31101)` as the name and the code; `Titan Gray` alone as the name.
fn color_and_code(text: &str) -> Option<(String, Option<String>)> {
    let squash = |text: &str| text.split_whitespace().collect::<Vec<_>>().join(" ");
    let Some((name, rest)) = text.split_once('(') else {
        let name = squash(text);
        return (!name.is_empty()).then_some((name, None));
    };
    let code = rest.strip_suffix(')')?.trim();
    let name = squash(name);
    if name.is_empty() || code.is_empty() {
        return None;
    }
    Some((name, Some(code.to_string())))
}

fn bought_as(text: &str) -> Option<BoughtAs> {
    let text = text.to_lowercase();
    if text.contains("refill") {
        Some(BoughtAs::Refill)
    } else if text.contains("spool") {
        Some(BoughtAs::Spool)
    } else {
        None
    }
}

/// `1 kg`, `1kg`, `500 g` or `0.5kg` in grams.
pub fn grams(text: &str) -> Option<Decimal> {
    let text = text.to_lowercase().replace(' ', "");
    let (number, scale) = match text.strip_suffix("kg") {
        Some(number) => (number, Decimal::from(1000)),
        None => (text.strip_suffix('g')?, Decimal::ONE),
    };
    let grams = Decimal::from_str(number).ok()?.checked_mul(scale)?;
    (grams > Decimal::ZERO).then_some(grams.normalize())
}

#[cfg(test)]
mod tests {
    use rust_decimal::Decimal;

    use super::filament;
    use crate::spool::BoughtAs;

    #[test]
    fn a_variant_names_its_color_code_how_it_is_sold_and_its_weight() {
        let read = filament(
            "Bambu Lab",
            " PLA Basic ",
            "Titan  Gray (31101) / Refill / 1 kg",
        )
        .expect("filament");
        assert_eq!(read.product, "PLA Basic");
        assert_eq!(read.color.as_deref(), Some("Titan Gray"));
        assert_eq!(read.code.as_deref(), Some("31101"));
        assert_eq!(read.bought_as, BoughtAs::Refill);
        assert_eq!(read.net_grams, Some(Decimal::from(1000)));
        let half = filament(
            "Bambu Lab",
            "PLA Basic",
            "Black / Filament with spool / 500 g",
        )
        .expect("filament");
        assert_eq!(
            (half.code, half.net_grams),
            (None, Some(Decimal::from(500)))
        );
        let small = filament("Bambu Lab", "PLA", "Red (1) / spool / 0.25kg").expect("filament");
        assert_eq!(small.net_grams, Some(Decimal::from(250)));
    }

    #[test]
    fn anything_else_is_not_filament() {
        for variant in [
            "0.4mm",
            "Red (10200) / Refill",
            "Red (10200) / Box / 1kg",
            "Red (10200) / Refill / heavy",
            "Red (10200) / Refill / 0 kg",
            " (10200) / Refill / 1kg",
            "Red () / Refill / 1kg",
            "Red (10200 / Refill / 1kg",
            " / Refill / 1kg",
            "Red (10200) / Refill / 79228162514264337593543950335kg",
        ] {
            assert_eq!(filament("Bambu Lab", "PLA", variant), None, "{variant}");
        }
    }
}
