//! Storing a reviewed purchase (ADR 0026): the order's details, each line with the spools the
//! person kept, and whether they arrived. The file is not sent again; the review's lines, as the
//! person changed them, are. Each spool gets the order's details and its line's total shared
//! evenly among the line's spools, or $0.00 for a gift.

use chrono::NaiveDate;
use rust_decimal::Decimal;
use serde::Deserialize;
use uuid::Uuid;

use super::money::each;
use crate::place::Destination;
use crate::spool::BoughtAs;
use crate::spool::NewSpools;
use crate::spool::ToChoose;

/// The most spools one purchase adds: more than any order a person reviews holds.
pub const MOST_PURCHASED: usize = 200;

/// A spool's grams when the invoice does not say: the common 1 kg.
pub const USUAL_GRAMS: Decimal = Decimal::ONE_THOUSAND;

/// A reviewed purchase as the person confirms it.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Purchase {
    pub order: PurchaseOrder,
    /// The filament lines the person kept, each with its spools.
    pub lines: Vec<PurchaseLine>,
    /// Not arrived yet: added On order, with no place.
    #[serde(default)]
    pub on_order: bool,
    /// Where the spools go when they arrived. Only one spool can take an AMS position.
    #[serde(default)]
    pub to: Option<Destination>,
}

/// The order's details, which each spool keeps.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PurchaseOrder {
    /// Purchased from.
    pub seller: String,
    #[serde(default)]
    pub order_number: Option<String>,
    #[serde(default)]
    pub bought_on: Option<NaiveDate>,
    /// Without one, the spools are added without a price.
    #[serde(default)]
    pub currency: Option<String>,
}

/// One line of the purchase.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PurchaseLine {
    /// The name the seller gave, which a spool whose filament is to be chosen keeps.
    pub name: String,
    /// After the line's promotions, before tax and shipping.
    pub total: Decimal,
    #[serde(default)]
    pub gift: bool,
    #[serde(default)]
    pub bought_as: Option<BoughtAs>,
    /// The filament on one spool, when the line says.
    #[serde(default)]
    pub net_grams: Option<Decimal>,
    pub spools: Vec<PurchaseSpool>,
}

/// One spool of a line: a catalog color, or a filament to be chosen from its likely matches.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PurchaseSpool {
    #[serde(default)]
    pub color_id: Option<Uuid>,
    #[serde(default)]
    pub candidates: Vec<Uuid>,
}

impl Purchase {
    /// What is wrong with the purchase, the first rule it breaks; `None` when it breaks none.
    pub fn refusal(&self) -> Option<String> {
        let spools = self.spool_count();
        let placed = self.to.is_some();
        // Checked before it is shared, as a share of a total just below 0 rounds to 0.
        let below_zero = self.lines.iter().any(|line| line.total < Decimal::ZERO);
        let several_positioned =
            spools > 1 && self.to.as_ref().is_some_and(|to| to.position.is_some());
        [
            (
                spools == 0,
                "Choose at least one spool to import.".to_string(),
            ),
            (
                spools > MOST_PURCHASED,
                format!("Import at most {MOST_PURCHASED} spools at once."),
            ),
            (
                self.on_order && placed,
                "Spools on order have no place until they are received.".to_string(),
            ),
            (
                !self.on_order && self.place().is_none(),
                "Choose a place to put them in.".to_string(),
            ),
            (below_zero, "The price cannot be below 0.".to_string()),
            (
                several_positioned,
                "Only one spool can take an AMS position.".to_string(),
            ),
        ]
        .into_iter()
        .find_map(|(broken, text)| broken.then_some(text))
    }

    fn spool_count(&self) -> usize {
        self.lines.iter().map(|line| line.spools.len()).sum()
    }

    fn place(&self) -> Option<&str> {
        self.to.as_ref().and_then(|to| to.place.as_deref())
    }

    /// Each spool as Add a spool takes it, in line order, on order or with no place yet: a
    /// spool that arrived is moved to its place once added.
    pub fn new_spools(&self) -> Vec<NewSpools> {
        self.lines
            .iter()
            .flat_map(|line| {
                line.spools
                    .iter()
                    .map(move |spool| self.new_spool(line, spool))
            })
            .collect()
    }

    fn new_spool(&self, line: &PurchaseLine, spool: &PurchaseSpool) -> NewSpools {
        let currency = self.order.currency.clone();
        NewSpools {
            color_id: spool.color_id,
            custom: None,
            to_choose: to_choose(line, spool),
            like: None,
            count: 1,
            starting_weight_grams: line.net_grams.unwrap_or(USUAL_GRAMS),
            bought_as: line.bought_as.unwrap_or(BoughtAs::Spool),
            empty_spool_weight_grams: None,
            place: None,
            position: None,
            price: currency.as_ref().map(|_| line.price_each()),
            currency,
            seller: Some(self.order.seller.clone()),
            order_number: self.order.order_number.clone(),
            bought_on: self.order.bought_on,
            lot: None,
            nfc_tag: None,
            rfid_tag: None,
            remaining_weight_grams: None,
            size: None,
            notes: line.gift.then(|| "Gift".to_string()),
            on_order: self.on_order,
        }
    }
}

impl PurchaseLine {
    /// The line's total shared among its spools, or 0 for a gift.
    fn price_each(&self) -> Decimal {
        let spools = u32::try_from(self.spools.len()).unwrap_or(u32::MAX);
        if self.gift {
            return Decimal::ZERO;
        }
        each(self.total, spools)
    }
}

/// The filament still to be chosen for a spool with no color: the line's name and its likely
/// matches.
fn to_choose(line: &PurchaseLine, spool: &PurchaseSpool) -> Option<ToChoose> {
    match spool.color_id {
        Some(_) => None,
        None => Some(ToChoose {
            name: line.name.clone(),
            candidates: spool.candidates.clone(),
        }),
    }
}
