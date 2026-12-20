//! Prusa's store: the receipt Global-e, which sells for Prusa outside Europe, makes as a PDF. Its
//! items table gives each line as its description, which may wrap onto the next runs, then its
//! quantity, unit price and item subtotal, such as `Prusament ASA Natural 800g (NFC)`, `3`,
//! `$ 25.99`, `$ 77.97`. The table ends at a note on duties or at `Items Total`. Prusament lines
//! name no color code, so the catalog matches them by name; a bundle, such as
//! `Prusament ASA Color Bundle 5+1 FREE`, names no colors at all.

use chrono::NaiveDate;

use super::Filament;
use super::Invoice;
use super::Line;
use super::Vendor;
use super::bundle;
use super::money;
use super::money::amount;
use super::quantity;
use super::variant::grams;
use crate::spool::BoughtAs;

/// The maker of Prusament, as the catalog names it.
const BRAND: &str = "Prusament";

/// The receipt in a PDF's `lines`, when Global-e made it for a Prusa order.
pub fn from_pdf(lines: &[String]) -> Option<Invoice> {
    if !lines.iter().any(|line| line.starts_with("Global-e")) {
        return None;
    }
    let start = lines.iter().position(|line| line == "Item subtotal")? + 1;
    let end = start + lines[start..].iter().position(|line| ends_items(line))?;
    let items = items(&lines[start..end])?;
    if !items
        .iter()
        .any(|line| line.name.to_lowercase().contains("prusa"))
    {
        return None;
    }
    Some(Invoice {
        vendor: Some(Vendor::Prusa),
        seller: Vendor::Prusa.name().to_string(),
        order_number: value(lines, "Order #"),
        order_date: value(lines, "Order date")
            .and_then(|date| NaiveDate::parse_from_str(&date, "%d %B %Y").ok()),
        invoice_date: None,
        currency: currency(lines),
        lines: items,
    })
}

fn ends_items(line: &str) -> bool {
    line == "Items Total" || line.starts_with("Duties and fees")
}

/// Each item in the table's `lines`; `None` when a run is left over, an item is missing a price,
/// or there are none. A price is never part of a description, so an item whose subtotal is
/// missing is not read into the next.
fn items(lines: &[String]) -> Option<Vec<Line>> {
    let mut read = Vec::new();
    let mut name: Vec<&str> = Vec::new();
    let mut at = 0;
    while at < lines.len() {
        match item(&name, &lines[at..]) {
            Some(line) => {
                read.push(line);
                name.clear();
                at += 3;
            }
            None if is_price(&lines[at]) => return None,
            None => {
                name.push(&lines[at]);
                at += 1;
            }
        }
    }
    (name.is_empty() && !read.is_empty()).then_some(read)
}

/// Whether `run` is an amount of money with its symbol, such as `$ 25.99`.
fn is_price(run: &str) -> bool {
    run.starts_with(['$', '€', '£']) && amount(run).is_some()
}

/// The item named by `name` whose quantity, unit price and subtotal start `rest`.
fn item(name: &[&str], rest: &[String]) -> Option<Line> {
    let [quantity_run, unit_price, subtotal, ..] = rest else {
        return None;
    };
    let quantity = quantity(quantity_run)?;
    amount(unit_price)?;
    let total = amount(subtotal)?;
    let name = (!name.is_empty()).then(|| name.join(" "))?;
    Some(Line {
        filament: filament(&name),
        name,
        detail: None,
        sku: None,
        quantity,
        total,
        gift: total.is_zero(),
    })
}

/// The Prusament a line's `name` is, when it is Prusament: `Prusament ASA Natural 800g (NFC)`
/// is ASA Natural, 800 g on a spool.
fn filament(name: &str) -> Option<Filament> {
    let rest = name.strip_prefix(BRAND)?.trim_start();
    let bundled = bundle::is_bundle(rest);
    let words: Vec<&str> = rest
        .split_whitespace()
        .filter(|word| !word.starts_with('('))
        .collect();
    let net_grams = words.iter().find_map(|word| grams(word));
    let product = if bundled {
        bundle::product(rest)
    } else {
        words
            .iter()
            .filter(|word| grams(word).is_none())
            .copied()
            .collect::<Vec<_>>()
            .join(" ")
    };
    Some(Filament {
        brand: BRAND.to_string(),
        product,
        color: None,
        code: None,
        bought_as: BoughtAs::Spool,
        net_grams,
        pack: if bundled {
            bundle::spools(rest)
        } else {
            Some(1)
        },
        bundle: bundled,
    })
}

/// The run after the run `label`.
fn value(lines: &[String], label: &str) -> Option<String> {
    let at = lines.iter().position(|line| line == label)?;
    lines.get(at + 1).cloned()
}

/// The receipt's currency: a plain `$` is USD on a receipt to the US, and others by their symbol.
fn currency(lines: &[String]) -> Option<String> {
    let dollars = lines.iter().any(|line| line.starts_with('$'));
    let to_us = lines
        .iter()
        .any(|line| line == "US" || line == "United States");
    if dollars && to_us {
        return Some("USD".to_string());
    }
    lines
        .iter()
        .find_map(|line| money::currency_of_symbol(line))
        .map(str::to_string)
}
