//! Amounts of money as invoices write them.

use std::str::FromStr;

use rust_decimal::Decimal;
use rust_decimal::RoundingStrategy;

/// The amount `text` writes, such as `$31.99`, `$ 25.99`, `€1,234.50` or `31.99`, when the
/// whole of it is one. A minus sign, before or after the symbol, makes it negative.
pub fn amount(text: &str) -> Option<Decimal> {
    let text = text.trim();
    let (negative, text) = match text.strip_prefix('-') {
        Some(rest) => (true, rest),
        None => (false, text),
    };
    let digits = text.trim_start_matches(['$', '€', '£']).trim_start();
    let (negative, digits) = match digits.strip_prefix('-') {
        Some(rest) => (true, rest),
        None => (negative, digits),
    };
    if digits.is_empty() || !digits.starts_with(|c: char| c.is_ascii_digit()) {
        return None;
    }
    let value = Decimal::from_str(&digits.replace(',', "")).ok()?;
    Some(if negative { -value } else { value })
}

/// `total` shared among `spools`, to the cent, half a cent rounding up.
pub fn each(total: Decimal, spools: u32) -> Decimal {
    if spools == 0 {
        return total;
    }
    (total / Decimal::from(spools))
        .round_dp_with_strategy(2, RoundingStrategy::MidpointAwayFromZero)
}

/// The currency the symbol in `text` names, when it names one plainly.
pub fn currency_of_symbol(text: &str) -> Option<&'static str> {
    if text.contains('€') {
        Some("EUR")
    } else if text.contains('£') {
        Some("GBP")
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use rust_decimal::Decimal;

    use super::amount;
    use super::currency_of_symbol;
    use super::each;

    fn money(text: &str) -> Decimal {
        text.parse().expect("money")
    }

    #[test]
    fn amounts_read_with_or_without_a_symbol_and_either_minus() {
        assert_eq!(amount("$31.99"), Some(money("31.99")));
        assert_eq!(amount("$ 25.99"), Some(money("25.99")));
        assert_eq!(amount("€1,234.50"), Some(money("1234.50")));
        assert_eq!(amount("-$20.99"), Some(money("-20.99")));
        assert_eq!(amount("$-0.00"), Some(money("0.00")));
        assert_eq!(amount("-0.00"), Some(money("0.00")));
        assert_eq!(amount("IOWA(6%)"), None);
        assert_eq!(amount("$"), None);
        assert_eq!(amount("1 kg"), None);
    }

    #[test]
    fn a_total_is_shared_to_the_cent_with_half_a_cent_rounding_up() {
        assert_eq!(each(money("41.59"), 2), money("20.80"));
        assert_eq!(each(money("83.17"), 4), money("20.79"));
        assert_eq!(each(money("9.99"), 0), money("9.99"));
    }

    #[test]
    fn only_the_euro_and_pound_signs_name_a_currency() {
        assert_eq!(currency_of_symbol("Total €12.00"), Some("EUR"));
        assert_eq!(currency_of_symbol("£3"), Some("GBP"));
        assert_eq!(currency_of_symbol("$3"), None);
    }
}
