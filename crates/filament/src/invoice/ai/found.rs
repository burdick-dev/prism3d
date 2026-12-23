//! A model's answer, as [`super::schema`] shapes it, and the invoice it gives. The answer is
//! checked as any input is: text is trimmed and capped, and a line whose quantity or total is not
//! one an invoice holds is left out.

use chrono::NaiveDate;
use rust_decimal::Decimal;
use serde::Deserialize;
use serde::Serialize;

use crate::invoice::Filament;
use crate::invoice::Invoice;
use crate::invoice::Line;
use crate::invoice::MAX_QUANTITY;
use crate::spool::BoughtAs;

/// The most characters kept from one field.
const MOST_CHARACTERS: usize = 300;

/// The most lines kept from one answer.
const MOST_LINES: usize = 500;

/// What the model found in the file.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Found {
    /// Whether the file shows a purchase at all.
    #[serde(default)]
    pub purchase: bool,
    pub seller: Option<String>,
    pub order_number: Option<String>,
    /// `YYYY-MM-DD`, as the schema asks.
    pub order_date: Option<String>,
    pub invoice_date: Option<String>,
    pub currency: Option<String>,
    #[serde(default)]
    pub lines: Vec<FoundLine>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FoundLine {
    #[serde(default)]
    pub name: String,
    pub detail: Option<String>,
    pub sku: Option<String>,
    pub quantity: Option<f64>,
    pub total: Option<Decimal>,
    #[serde(default)]
    pub gift: bool,
    pub filament: Option<FoundFilament>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FoundFilament {
    pub brand: Option<String>,
    pub product: Option<String>,
    pub color: Option<String>,
    pub code: Option<String>,
    pub bought_as: Option<BoughtAs>,
    pub net_grams: Option<Decimal>,
    pub pack: Option<f64>,
    #[serde(default)]
    pub bundle: bool,
}

/// Why an answer gives no invoice: the file shows no purchase, or none of its lines.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Nothing {
    NoPurchase,
    NoItems,
}

impl Found {
    /// The invoice the answer gives.
    pub fn invoice(&self) -> Result<Invoice, Nothing> {
        if !self.purchase {
            return Err(Nothing::NoPurchase);
        }
        let lines: Vec<Line> = self.lines.iter().filter_map(FoundLine::line).collect();
        if lines.is_empty() {
            return Err(Nothing::NoItems);
        }
        Ok(Invoice {
            vendor: None,
            seller: text(self.seller.as_deref()).unwrap_or_default(),
            order_number: text(self.order_number.as_deref()),
            order_date: date(self.order_date.as_deref()),
            invoice_date: date(self.invoice_date.as_deref()),
            currency: currency(self.currency.as_deref()),
            lines: lines.into_iter().take(MOST_LINES).collect(),
        })
    }
}

impl FoundLine {
    fn line(&self) -> Option<Line> {
        let total = match self.gift {
            true => Decimal::ZERO,
            false => money(self.total)?,
        };
        Some(Line {
            name: text(Some(&self.name))?,
            detail: text(self.detail.as_deref()),
            sku: text(self.sku.as_deref()),
            quantity: count(self.quantity, MAX_QUANTITY)?,
            total,
            gift: self.gift,
            filament: self.filament.as_ref().and_then(FoundFilament::filament),
        })
    }
}

impl FoundFilament {
    fn filament(&self) -> Option<Filament> {
        Some(Filament {
            brand: text(self.brand.as_deref())?,
            product: text(self.product.as_deref())?,
            color: text(self.color.as_deref()),
            code: text(self.code.as_deref()),
            bought_as: self.bought_as.unwrap_or(BoughtAs::Spool),
            net_grams: self
                .net_grams
                .filter(|grams| grams.is_sign_positive() && !grams.is_zero()),
            // One spool to each, unless it is a bundle that does not say.
            pack: count(self.pack, MAX_QUANTITY).or((!self.bundle).then_some(1)),
            bundle: self.bundle,
        })
    }
}

/// `value` trimmed and capped, or none when it is blank.
fn text(value: Option<&str>) -> Option<String> {
    let value = value?.split_whitespace().collect::<Vec<_>>().join(" ");
    let value: String = value.chars().take(MOST_CHARACTERS).collect();
    (!value.is_empty()).then_some(value)
}

/// An amount of money, not below zero, as the answer wrote it: a JSON number read as a float
/// keeps no more than its four decimal places.
fn money(value: Option<Decimal>) -> Option<Decimal> {
    let value = value?.round_dp(4).normalize();
    (!value.is_sign_negative()).then_some(value)
}

/// A whole number from 1 to `most`.
fn count(value: Option<f64>, most: u32) -> Option<u32> {
    let value = value.filter(|value| value.fract() == 0.0)?;
    let whole = u32::try_from(Decimal::try_from(value).ok()?).ok()?;
    (1..=most).contains(&whole).then_some(whole)
}

fn date(value: Option<&str>) -> Option<NaiveDate> {
    NaiveDate::parse_from_str(value?.trim(), "%Y-%m-%d").ok()
}

/// An ISO 4217 code: three letters, kept in capitals.
fn currency(value: Option<&str>) -> Option<String> {
    let value = value?.trim().to_ascii_uppercase();
    (value.len() == 3 && value.chars().all(|letter| letter.is_ascii_uppercase())).then_some(value)
}
