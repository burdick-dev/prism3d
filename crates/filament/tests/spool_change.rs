//! The rules for changing a spool after it is added.

use filament::spool::Refusal;
use filament::spool_change::NewReusableSpool;
use filament::spool_change::SpoolEdit;
use filament::spool_change::Weighing;
use filament::spool_change::WeighingRefusal;
use rust_decimal::Decimal;

fn grams(value: &str) -> Decimal {
    value.parse().expect("decimal")
}

fn edit() -> SpoolEdit {
    SpoolEdit {
        starting_weight_grams: grams("1000"),
        empty_spool_weight_grams: Some(grams("145")),
        bought_on: None,
        seller: Some("  Polymaker ".to_string()),
        order_number: Some(" 112-4471 ".to_string()),
        price: Some(grams("24.999")),
        currency: Some("usd".to_string()),
        lot: Some("   ".to_string()),
        notes: Some("Strings above 220 °C.".to_string()),
    }
}

#[test]
fn an_edit_is_kept_tidy_and_a_blank_field_clears() {
    let checked = edit().check().expect("checked");
    assert_eq!(checked.seller.as_deref(), Some("Polymaker"));
    assert_eq!(checked.lot, None);
    assert_eq!(checked.order_number.as_deref(), Some("112-4471"));
    let blank = SpoolEdit {
        order_number: Some("  ".to_string()),
        ..edit()
    };
    assert_eq!(blank.check().expect("checked").order_number, None);
    let price = checked.price.expect("price");
    assert_eq!(
        (price.amount, price.currency.as_str()),
        (grams("25.00"), "USD")
    );
}

#[test]
fn an_edit_keeps_the_add_rules() {
    let nothing = SpoolEdit {
        starting_weight_grams: grams("0.0001"),
        ..edit()
    };
    assert_eq!(nothing.check(), Err(Refusal::StartingWeight));
    let negative = SpoolEdit {
        empty_spool_weight_grams: Some(grams("-0.0001")),
        ..edit()
    };
    assert_eq!(negative.check(), Err(Refusal::EmptySpoolWeight));
    let no_currency = SpoolEdit {
        currency: None,
        ..edit()
    };
    assert_eq!(no_currency.check(), Err(Refusal::PriceWithoutCurrency));
}

fn weighing(scale: Option<&str>, remaining: Option<&str>) -> Weighing {
    Weighing {
        scale_grams: scale.map(grams),
        remaining_grams: remaining.map(grams),
    }
}

#[test]
fn a_scale_reading_less_the_holder_is_what_is_left() {
    assert_eq!(
        weighing(Some("785"), None).remaining(grams("145")),
        Ok(grams("640"))
    );
    // A refill with no holder is weighed on its own.
    assert_eq!(
        weighing(Some("1000"), None).remaining(Decimal::ZERO),
        Ok(grams("1000"))
    );
    assert_eq!(
        weighing(None, Some("640")).remaining(grams("145")),
        Ok(grams("640"))
    );
}

#[test]
fn a_weighing_it_cannot_trust_is_refused() {
    assert_eq!(
        weighing(Some("100"), None).remaining(grams("145")),
        Err(WeighingRefusal::BelowHolder(grams("145")))
    );
    assert_eq!(
        weighing(None, None).remaining(Decimal::ZERO),
        Err(WeighingRefusal::OneReading)
    );
    assert_eq!(
        weighing(Some("785"), Some("640")).remaining(Decimal::ZERO),
        Err(WeighingRefusal::OneReading)
    );
    assert_eq!(
        weighing(None, Some("-1")).remaining(Decimal::ZERO),
        Err(WeighingRefusal::Negative)
    );
    assert_eq!(
        WeighingRefusal::BelowHolder(grams("145.000")).message(),
        "The scale reads less than the empty spool (145 g). Check the reading."
    );
}

#[test]
fn a_reusable_spool_needs_a_name_and_a_weight_of_0_g_or_more() {
    let bambu = NewReusableSpool {
        name: " Bambu reusable spool ".to_string(),
        empty_weight_grams: grams("250"),
    };
    assert_eq!(
        bambu.check(),
        Ok(("Bambu reusable spool".to_string(), grams("250")))
    );
    let blank = NewReusableSpool {
        name: " ".to_string(),
        empty_weight_grams: grams("250"),
    };
    assert!(blank.check().is_err());
    let negative = NewReusableSpool {
        name: "Sunlu".to_string(),
        empty_weight_grams: grams("-1"),
    };
    assert!(negative.check().is_err());
}
