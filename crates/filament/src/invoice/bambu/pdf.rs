//! Bambu Lab's invoice PDF. Its items table gives each line as text runs: an optional `Gift`, the
//! product, `SKU: …` and `Variant: …` (either may wrap onto the next runs), the quantity, then the
//! amounts: the unit price, the product discount, the tax, and last the line's subtotal after the
//! discount and before tax.

use chrono::NaiveDate;

use super::super::Invoice;
use super::super::Line;
use super::super::Vendor;
use super::super::money::amount;
use super::super::quantity;
use super::currency;
use super::filament;

/// The invoice in a PDF's `lines`, when it is Bambu Lab's.
pub fn from_pdf(lines: &[String]) -> Option<Invoice> {
    if !lines
        .iter()
        .any(|line| line.to_lowercase().contains("bambulab"))
    {
        return None;
    }
    let skus: Vec<usize> = (1..lines.len())
        .filter(|&at| lines[at].starts_with("SKU:"))
        .collect();
    if skus.is_empty() {
        return None;
    }
    let read = skus
        .iter()
        .enumerate()
        .map(|(nth, &at)| item(lines, at, item_end(lines, &skus, nth)))
        .collect::<Option<Vec<Line>>>()?;
    Some(Invoice {
        vendor: Some(Vendor::BambuLab),
        seller: Vendor::BambuLab.name().to_string(),
        order_number: value(lines, "Order Number:"),
        order_date: None,
        invoice_date: value(lines, "Invoice Date:")
            .and_then(|date| NaiveDate::parse_from_str(&date, "%Y-%m-%d").ok()),
        currency: currency(lines),
        lines: read,
    })
}

/// Where the `nth` item ends: where the next starts, or at the header after the last.
fn item_end(lines: &[String], skus: &[usize], nth: usize) -> usize {
    match skus.get(nth + 1) {
        Some(&next) => first_of_item(lines, next),
        None => (skus[nth]..lines.len())
            .find(|&after| lines[after] == "INVOICE")
            .unwrap_or(lines.len()),
    }
}

/// Where the item whose `SKU:` run is at `sku` starts: its product, or the `Gift` before it.
fn first_of_item(lines: &[String], sku: usize) -> usize {
    let product = sku - 1;
    if product > 0 && lines[product - 1] == "Gift" {
        product - 1
    } else {
        product
    }
}

/// The item whose `SKU:` run is at `sku`, read up to `end`.
fn item(lines: &[String], sku: usize, end: usize) -> Option<Line> {
    let name = lines[sku - 1].clone();
    let gift = first_of_item(lines, sku) < sku - 1;
    let quantity_at = (sku..end).find(|&at| quantity(&lines[at]).is_some())?;
    let variant_at = (sku..quantity_at).find(|&at| lines[at].starts_with("Variant:"));
    let sku_text = lines[sku..variant_at.unwrap_or(quantity_at)]
        .concat()
        .trim_start_matches("SKU:")
        .trim()
        .to_string();
    let variant = variant_at.map(|at| {
        lines[at..quantity_at]
            .join(" ")
            .trim_start_matches("Variant:")
            .trim()
            .to_string()
    });
    let amounts: Vec<_> = lines[quantity_at + 1..end]
        .iter()
        .filter_map(|line| amount(line))
        .collect();
    let total = *amounts.last()?;
    Some(Line {
        filament: filament(&name, variant.as_deref()),
        name,
        detail: variant,
        sku: (!sku_text.is_empty()).then_some(sku_text),
        quantity: quantity(&lines[quantity_at])?,
        total,
        gift,
    })
}

/// The value after `label`, on the same run or the next one.
fn value(lines: &[String], label: &str) -> Option<String> {
    let at = lines.iter().position(|line| line.starts_with(label))?;
    let same = lines[at][label.len()..].trim();
    let value = if same.is_empty() {
        lines.get(at + 1)?.trim()
    } else {
        same
    };
    (!value.is_empty()).then(|| value.to_string())
}
