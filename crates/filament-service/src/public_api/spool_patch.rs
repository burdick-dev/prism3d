//! A JSON Merge Patch of a spool through the public API (ADR 0021), read into the app's two edits:
//! the spool's amounts, purchase and notes, and its own filament values over the catalog's.

use filament::details::Details;
use filament::details::Edits;
use filament::spool_change::SpoolEdit;
use serde_json::Value;

use super::spool_request::Reading;

/// The spool's form `now` with `patch` made to it, and the filament values it sets. A member left
/// out keeps its value, and `null` clears it; for a filament value, `null` goes back to the
/// catalog's. `details` are the values the spool shows, which a temperature range keeps an end of.
pub fn patched(
    patch: &Value,
    mut now: SpoolEdit,
    details: Option<&Details>,
    reading: &mut Reading,
) -> (SpoolEdit, Edits) {
    let Some(members) = reading.members(patch, "", &["filament", "amount", "purchase", "notes"])
    else {
        return (now, Edits::new());
    };
    let edits = match members.get("filament") {
        Some(Value::Null) => {
            reading.wrong(
                "/filament",
                "Clear each filament value by name, such as {\"brand\": null}.",
            );
            Edits::new()
        }
        Some(filament) => reading.filament(filament, details),
        None => Edits::new(),
    };
    if let Some(amount) = members.get("amount") {
        amounts(amount, &mut now, reading);
    }
    if let Some(purchase) = members.get("purchase") {
        purchased(purchase, &mut now, reading);
    }
    if let Some(notes) = members.get("notes")
        && let Some(notes) = reading.text(notes, "/notes", true)
    {
        now.notes = notes.as_str().map(str::to_string);
    }
    (now, edits)
}

fn amounts(amount: &Value, now: &mut SpoolEdit, reading: &mut Reading) {
    let Some(members) = reading.members(amount, "/amount", &["starting", "empty_spool"]) else {
        return;
    };
    if let Some(starting) = members.get("starting")
        && let Some(grams) = reading.grams(Some(starting), "/amount/starting")
    {
        now.starting_weight_grams = grams;
    }
    match members.get("empty_spool") {
        None => {}
        Some(Value::Null) => reading.wrong(
            "/amount/empty_spool",
            "An empty spool's weight can be corrected, not cleared.",
        ),
        Some(empty) => {
            now.empty_spool_weight_grams = reading.grams(Some(empty), "/amount/empty_spool");
        }
    }
}

/// `value` read by `read` when it is sent: `Some(None)` clears it, `None` keeps it, as for a
/// value that is not right, which `read` names in the reading.
fn merged<T>(value: Option<&Value>, read: impl FnOnce(&Value) -> Option<T>) -> Option<Option<T>> {
    match value? {
        Value::Null => Some(None),
        sent => read(sent).map(Some),
    }
}

fn purchased(purchase: &Value, now: &mut SpoolEdit, reading: &mut Reading) {
    let known = ["price", "seller", "order_number", "purchase_date", "lot"];
    let Some(members) = reading.members(purchase, "/purchase", &known) else {
        return;
    };
    if let Some(price) = merged(members.get("price"), |price| {
        reading.price(price, "/purchase/price")
    }) {
        (now.price, now.currency) = price.map_or((None, None), |(amount, currency)| {
            (Some(amount), Some(currency))
        });
    }
    for (name, field) in [
        ("seller", &mut now.seller),
        ("order_number", &mut now.order_number),
        ("lot", &mut now.lot),
    ] {
        let pointer = format!("/purchase/{name}");
        if let Some(text) = merged(members.get(name), |text| reading.text(text, &pointer, true)) {
            *field = text.and_then(|text| text.as_str().map(str::to_string));
        }
    }
    let date = merged(members.get("purchase_date"), |date| {
        reading.date(date, "/purchase/purchase_date")
    });
    if let Some(date) = date {
        now.bought_on = date;
    }
}

#[cfg(test)]
mod tests;
