//! What a purchase would add, for the person to check before anything is stored: the order's
//! details, each line matched to a catalog color by the maker's code or by its name, or left for
//! the person to choose, or a bundle whose colors the person chooses, or not filament, and each
//! spool's price.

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
use crate::catalog::Named;
use crate::spool::BoughtAs;

/// A purchase as the review shows it.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Review {
    /// The parser that read the invoice; none when a model read it.
    pub vendor: Option<Vendor>,
    pub order: Order,
    pub lines: Vec<LineReview>,
    /// Spools the filament lines would add, leaving out a bundle that does not say how many.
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
    /// Spools in one of what the line counts; 1 for a line that is not filament; `None` for a
    /// bundle that does not say, whose count the person gives.
    pub pack: Option<u32>,
    /// Spools the line adds: the pack times the quantity, or 0 for a line that is not filament;
    /// `None` when the pack is.
    pub spools: Option<u32>,
    pub total: Decimal,
    /// The line's total shared evenly among its spools, a bundle's free ones too, to the cent; 0
    /// for a gift; `None` until the spools are known.
    pub price_each: Option<Decimal>,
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
    /// One catalog color has the maker's code, or the line's name.
    Matched { color: ColorChoice },
    /// Filament whose color the person chooses: no catalog color, or several, have its code or
    /// name.
    Unmatched { candidates: Vec<ColorChoice> },
    /// A bundle: the person chooses each spool's color from its filament's colors, `candidates`,
    /// or leaves it to be chosen later.
    Bundle { candidates: Vec<ColorChoice> },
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
            seller: invoice.seller.clone(),
            order_number: invoice.order_number.clone(),
            bought_on: invoice.order_date.or(invoice.invoice_date),
            currency: invoice.currency.clone(),
        },
        spools: filament()
            .filter_map(|line| line.spools.map(u64::from))
            .sum(),
        total: filament().map(|line| line.total).sum(),
        lines,
    })
}

/// The catalog color `filament`'s code or name names, or the candidates when it names none or
/// several; for a bundle, its filament's colors.
fn matched(filament: &Filament, catalog: &Catalog) -> Result<Match, Error> {
    if filament.bundle {
        let candidates = choices(&bundle_colors(filament, catalog)?, catalog)?;
        return Ok(Match::Bundle { candidates });
    }
    let colors = choices(&named_colors(filament, catalog)?, catalog)?;
    Ok(match <[ColorChoice; 1]>::try_from(colors) {
        Ok([color]) => Match::Matched { color },
        Err(candidates) => Match::Unmatched { candidates },
    })
}

/// The colors `filament` names: by the maker's code when it has one, else by its words.
fn named_colors(filament: &Filament, catalog: &Catalog) -> Result<Vec<String>, Error> {
    if let Some(code) = &filament.code {
        return catalog.colors_with_code(&filament.brand, code);
    }
    let spool = Named {
        brand: &filament.brand,
        material: "",
        product: &filament.product,
        color: filament.color.as_deref().unwrap_or_default(),
        hex: None,
    };
    Ok(catalog
        .ranked_colors(spool)?
        .into_iter()
        .filter(|found| found.same_words)
        .map(|found| found.id)
        .collect())
}

/// The colors of the filament a bundle is of, such as Prusament ASA; none when the catalog does
/// not know it.
fn bundle_colors(filament: &Filament, catalog: &Catalog) -> Result<Vec<String>, Error> {
    match catalog.matching_filament(&filament.brand, "", &filament.product)? {
        Some(id) => catalog.filament_colors(&id),
        None => Ok(Vec::new()),
    }
}

/// The catalog colors `ids` name.
fn choices(ids: &[String], catalog: &Catalog) -> Result<Vec<ColorChoice>, Error> {
    let mut colors = Vec::new();
    for id in ids {
        colors.extend(catalog.color_choice(id)?);
    }
    Ok(colors)
}

fn line_review(line: &Line, catalog: &Catalog) -> Result<LineReview, Error> {
    let found = match &line.filament {
        None => Match::NotFilament,
        Some(filament) => matched(filament, catalog)?,
    };
    let pack = line
        .filament
        .as_ref()
        .map_or(Some(1), |filament| filament.pack);
    let spools = match &line.filament {
        Some(_) => pack.map(|pack| pack * line.quantity),
        None => Some(0),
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
            Some(Decimal::ZERO)
        } else {
            spools.map(|spools| each(line.total, spools.max(1)))
        },
        gift: line.gift,
        bought_as: line.filament.as_ref().map(|filament| filament.bought_as),
        net_grams: line
            .filament
            .as_ref()
            .and_then(|filament| filament.net_grams),
        color: line
            .filament
            .as_ref()
            .and_then(|filament| filament.color.clone()),
        code: line
            .filament
            .as_ref()
            .and_then(|filament| filament.code.clone()),
        found,
    })
}
