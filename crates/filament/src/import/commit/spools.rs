//! Each spool to add, from the spool in the file and what the person chose.

use std::collections::HashMap;

use rust_decimal::Decimal;

use super::NewSpool;
use super::Tags;
use super::details;
use super::filaments::Of;
use super::finished;
use super::notes;
use super::places::Places;
use super::refills::Holders;
use super::refused;
use crate::catalog::Catalog;
use crate::catalog::Error;
use crate::import::ImportedSpool;
use crate::spool::BoughtAs;
use crate::spool::Price;
use crate::spool::filled;
use crate::spool::grams;
use crate::spool::price;

/// What the person chose, for every spool.
pub(super) struct Decided<'a> {
    pub catalog: &'a Catalog,
    pub filaments: HashMap<String, Of>,
    pub places: Places,
    pub holders: Holders,
    /// The currency of prices the file gives without one.
    pub currency: Option<String>,
}

impl Decided<'_> {
    /// The spool to add for `spool`. A used-up spool is not placed and takes no tags.
    pub fn spool(&self, spool: &ImportedSpool, tags: &mut Tags) -> Result<NewSpool, Error> {
        let bought_as = spool.bought_as.unwrap_or(BoughtAs::Spool);
        let refill = bought_as == BoughtAs::Refill;
        let of = self.filaments.get(&spool.source_id);
        let made = details::made(self.catalog, of.unwrap_or(&Of::Custom(None)), spool, refill)?;
        let used_up = finished(spool);
        let in_use = !used_up;
        Ok(NewSpool {
            source_id: spool.source_id.clone(),
            catalog_id: made.catalog_id,
            details: made.details,
            edits: made.edits,
            remaining_grams: remaining(spool, used_up, made.starting),
            starting_grams: made.starting,
            bought_as,
            own_spool_grams: own_spool(spool, refill),
            holder: self.holders.of(spool).filter(|_| refill),
            price: self.price(spool)?,
            seller: notes::seller(spool),
            bought_on: spool.bought_on,
            lot: filled(spool.lot.clone()),
            notes: notes::notes(spool),
            place: self.places.of(spool).filter(|_| in_use),
            used_up,
            tags: tags.take(spool.tag_uids.iter().filter(|_| in_use)),
        })
    }

    /// The spool's price, in the file's currency or the one chosen for prices without one.
    fn price(&self, spool: &ImportedSpool) -> Result<Option<Price>, Error> {
        let currency = spool.currency.clone().or_else(|| self.currency.clone());
        price(spool.price, currency.filter(|_| spool.price.is_some()))
            .map_err(|refusal| refused(format!("Spool {}: {}", spool.source_id, refusal.message())))
    }
}

/// What is left: none on a used-up spool, else the file's, else its starting weight.
fn remaining(spool: &ImportedSpool, used_up: bool, starting: Decimal) -> Decimal {
    let left = spool.remaining_grams.map_or(starting, grams);
    if used_up { Decimal::ZERO } else { left }
}

/// The empty weight of its own spool; a refill has none.
fn own_spool(spool: &ImportedSpool, refill: bool) -> Option<Decimal> {
    spool
        .empty_spool_weight_grams
        .filter(|grams| !refill && *grams >= Decimal::ZERO)
        .map(grams)
}
