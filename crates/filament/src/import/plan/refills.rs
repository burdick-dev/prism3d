//! Refills by the empty-spool weight the file gives them: each weight becomes a reusable spool
//! type, which a person names or merges with one of theirs of the same weight.

use rust_decimal::Decimal;
use serde::Serialize;

use super::ReusableSpool;
use super::tally;
use crate::import::ImportedSpool;
use crate::spool::BoughtAs;

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct RefillWeight {
    /// Grams; `None` for refills the file gives no empty-spool weight.
    pub empty_grams: Option<Decimal>,
    pub refills: usize,
    pub source_ids: Vec<String>,
    /// Your reusable spool types of the same empty weight.
    pub reusable_spools: Vec<ReusableSpool>,
}

/// The most refills first, then the lighter weight, and refills without a weight last.
pub(super) fn by_weight(spools: &[&ImportedSpool], yours: &[ReusableSpool]) -> Vec<RefillWeight> {
    let refills = spools
        .iter()
        .filter(|spool| spool.bought_as == Some(BoughtAs::Refill))
        .map(|spool| {
            (
                spool
                    .empty_spool_weight_grams
                    .map(|grams| grams.normalize()),
                *spool,
            )
        });
    let mut weights: Vec<RefillWeight> = tally(refills)
        .into_iter()
        .map(|(empty_grams, source_ids)| RefillWeight {
            empty_grams,
            refills: source_ids.len(),
            source_ids,
            reusable_spools: same_weight(yours, empty_grams),
        })
        .collect();
    weights.sort_by(|a, b| {
        (a.empty_grams.is_none(), b.refills, a.empty_grams).cmp(&(
            b.empty_grams.is_none(),
            a.refills,
            b.empty_grams,
        ))
    });
    weights
}

fn same_weight(yours: &[ReusableSpool], weight: Option<Decimal>) -> Vec<ReusableSpool> {
    yours
        .iter()
        .filter(|reusable| Some(reusable.empty_grams) == weight)
        .cloned()
        .collect()
}
