//! What a purchase would add, for the person to check before anything is stored: the order's
//! details, each line matched to a catalog color by the maker's code, or left for the person to
//! choose, or not filament, and each spool's price.

use chrono::NaiveDate;
use rust_decimal::Decimal;
use serde::Serialize;

use super::Filament;
use super::Invoice;
use super::Line;
use super::Vendor;
use super::money::each;
use crate::catalog::Catalog;
use crate::catalog::ColorChoice;
use crate::catalog::Error;
use crate::spool::BoughtAs;

/// A purchase as the review shows it.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Review {
    pub vendor: Vendor,
    pub order: Order,
    pub lines: Vec<LineReview>,
    /// Spools the filament lines would add.
    pub spools: u64,
    /// The filament lines' totals together, after promotions, before tax and shipping.
    pub total: Decimal,
}

/// The order's details, as each spool it adds keeps them.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Order {
    /// Purchased from.
    pub seller: String,
    pub order_number: Option<String>,
    /// The order date, or the invoice date when the file has no order date.
    pub bought_on: Option<NaiveDate>,
    pub currency: Option<String>,
}

/// One line, and what it would add.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct LineReview {
    pub name: String,
    pub detail: Option<String>,
    pub sku: Option<String>,
    pub quantity: u32,
    /// Spools in one of what the line counts; 1 for a line that is not filament.
    pub pack: u32,
    /// Spools the line adds: the pack times the quantity, or 0 for a line that is not filament.
    pub spools: u32,
    pub total: Decimal,
    /// The line's total shared among its spools, to the cent; 0 for a gift.
    pub price_each: Decimal,
    pub gift: bool,
    /// How it was bought, the filament on a spool, and the maker's color as the file names them.
    pub bought_as: Option<BoughtAs>,
    pub net_grams: Option<Decimal>,
    pub color: Option<String>,
    pub code: Option<String>,
    #[serde(rename = "match")]
    pub found: Match,
}

/// What a line is.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Match {
    /// One catalog color has the maker's code.
    Matched { color: ColorChoice },
    /// Filament whose color the person chooses: no catalog color, or several, have its code.
    Unmatched { candidates: Vec<ColorChoice> },
    /// Not filament, such as a nozzle. Left out unless the person turns it back on.
    NotFilament,
}

/// The review of `invoice`, its lines matched to `catalog`.
pub fn review(invoice: &Invoice, catalog: &Catalog) -> Result<Review, Error> {
    let lines = invoice
        .lines
        .iter()
        .map(|line| line_review(line, catalog))
        .collect::<Result<Vec<_>, _>>()?;
    let filament = || {
        lines
            .iter()
            .filter(|line| !matches!(line.found, Match::NotFilament))
    };
    Ok(Review {
        vendor: invoice.vendor,
        order: Order {
            seller: invoice.vendor.name().to_string(),
            order_number: invoice.order_number.clone(),
            bought_on: invoice.order_date.or(invoice.invoice_date),
            currency: invoice.currency.clone(),
        },
        spools: filament().map(|line| u64::from(line.spools)).sum(),
        total: filament().map(|line| line.total).sum(),
        lines,
    })
}

/// The catalog color `filament`'s code names, or the candidates when it names none or several.
fn matched(filament: &Filament, catalog: &Catalog) -> Result<Match, Error> {
    let ids = match &filament.code {
        Some(code) => catalog.colors_with_code(&filament.brand, code)?,
        None => Vec::new(),
    };
    let mut colors = Vec::new();
    for id in &ids {
        colors.extend(catalog.color_choice(id)?);
    }
    Ok(match <[ColorChoice; 1]>::try_from(colors) {
        Ok([color]) => Match::Matched { color },
        Err(candidates) => Match::Unmatched { candidates },
    })
}

fn line_review(line: &Line, catalog: &Catalog) -> Result<LineReview, Error> {
    let found = match &line.filament {
        None => Match::NotFilament,
        Some(filament) => matched(filament, catalog)?,
    };
    let pack = line.filament.as_ref().map_or(1, |filament| filament.pack);
    let spools = if line.filament.is_some() {
        pack * line.quantity
    } else {
        0
    };
    Ok(LineReview {
        name: line.name.clone(),
        detail: line.detail.clone(),
        sku: line.sku.clone(),
        quantity: line.quantity,
        pack,
        spools,
        total: line.total,
        price_each: if line.gift {
            Decimal::ZERO
        } else {
            each(line.total, spools.max(1))
        },
        gift: line.gift,
        bought_as: line.filament.as_ref().map(|filament| filament.bought_as),
        net_grams: line.filament.as_ref().map(|filament| filament.net_grams),
        color: line
            .filament
            .as_ref()
            .map(|filament| filament.color.clone()),
        code: line
            .filament
            .as_ref()
            .and_then(|filament| filament.code.clone()),
        found,
    })
}
