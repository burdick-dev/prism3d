//! Bambu Lab's order emails, such as "Your order … is confirmed". Under "Order Summary" each line
//! is `PLA Basic x 4`, its variant, any promotions such as `Filament Bulk Sale -$20.99`, then the
//! line's total after them and the price before them. A free gift has `Gift` before it and one
//! amount. The summary ends at `Subtotal`.

use super::super::Invoice;
use super::super::Line;
use super::super::Vendor;
use super::super::document::Email;
use super::super::money::amount;
use super::currency;
use super::filament;

/// The order in `email`, when Bambu Lab sent it.
pub fn from_email(email: &Email) -> Option<Invoice> {
    if !(email.from.ends_with("@bambulab.com") || email.from.ends_with(".bambulab.com")) {
        return None;
    }
    let start = email
        .lines
        .iter()
        .position(|line| line == "Order Summary")?
        + 1;
    let end = start
        + email.lines[start..]
            .iter()
            .position(|line| line.starts_with("Subtotal"))?;
    let lines = items(&email.lines[start..end])?;
    Some(Invoice {
        vendor: Some(Vendor::BambuLab),
        seller: Vendor::BambuLab.name().to_string(),
        order_number: order_number(&email.subject),
        order_date: email.sent_on,
        invoice_date: None,
        currency: currency(&email.lines),
        lines,
    })
}

/// Each item in the summary's `lines`; `None` when one does not read, or there are none.
fn items(lines: &[String]) -> Option<Vec<Line>> {
    let heads: Vec<usize> = (0..lines.len())
        .filter(|&at| head(&lines[at]).is_some())
        .collect();
    let mut read = Vec::new();
    for (nth, &at) in heads.iter().enumerate() {
        let end = heads.get(nth + 1).copied().unwrap_or(lines.len());
        let gift = at > 0 && lines[at - 1] == "Gift";
        read.push(item(&lines[at..end], gift)?);
    }
    (!read.is_empty()).then_some(read)
}

/// The item whose head, `PLA Basic x 4`, is the first of `lines`.
fn item(lines: &[String], gift: bool) -> Option<Line> {
    let (name, quantity) = head(&lines[0])?;
    let rest = lines[1..].iter().filter(|line| line.as_str() != "Gift");
    let mut variant = None;
    let mut total = None;
    for line in rest {
        match amount(line) {
            Some(value) if total.is_none() && value >= rust_decimal::Decimal::ZERO => {
                total = Some(value);
            }
            Some(_) => {}
            None if variant.is_none() && !is_promotion(line) => variant = Some(line.clone()),
            None => {}
        }
    }
    Some(Line {
        filament: filament(&name, variant.as_deref()),
        name,
        detail: variant,
        sku: None,
        quantity,
        total: total?,
        gift,
    })
}

/// `PLA Basic x 4` as the product and the quantity.
fn head(line: &str) -> Option<(String, u32)> {
    let (name, quantity) = line.rsplit_once(" x ")?;
    let quantity = super::super::quantity(quantity)?;
    let name = name.trim();
    (!name.is_empty()).then(|| (name.to_string(), quantity))
}

/// A promotion, such as `Filament Bulk Sale -$20.99`: words, then an amount taken off.
fn is_promotion(line: &str) -> bool {
    line.rsplit_once(' ')
        .and_then(|(_, last)| amount(last))
        .is_some_and(|value| value < rust_decimal::Decimal::ZERO)
}

/// The order number in a subject such as `Your order us808676141127725056 is confirmed`.
fn order_number(subject: &str) -> Option<String> {
    let mut words = subject.split_whitespace();
    words.find(|word| word.eq_ignore_ascii_case("order"))?;
    let number = words
        .next()?
        .trim_matches(|c: char| !c.is_ascii_alphanumeric());
    (!number.is_empty()).then(|| number.to_string())
}
