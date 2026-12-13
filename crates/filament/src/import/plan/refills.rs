//! Refills by the empty-spool weight the file gives them: each weight becomes a reusable spool
//! type, which a person names or merges with one of theirs of the same weight.

use rust_decimal::Decimal;
use serde::Serialize;

use super::ReusableSpool;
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
    let mut weights: Vec<RefillWeight> = Vec::new();
    let refills = spools
        .iter()
        .filter(|spool| spool.bought_as == Some(BoughtAs::Refill));
    for spool in refills {
        let weight = spool
            .empty_spool_weight_grams
            .map(|grams| grams.normalize());
        match weights.iter_mut().find(|known| known.empty_grams == weight) {
            Some(known) => {
                known.refills += 1;
                known.source_ids.push(spool.source_id.clone());
            }
            None => weights.push(RefillWeight {
                empty_grams: weight,
                refills: 1,
                source_ids: vec![spool.source_id.clone()],
                reusable_spools: yours
                    .iter()
                    .filter(|reusable| Some(reusable.empty_grams) == weight)
                    .cloned()
                    .collect(),
            }),
        }
    }
    weights.sort_by(|a, b| {
        (a.empty_grams.is_none(), b.refills, a.empty_grams).cmp(&(
            b.empty_grams.is_none(),
            a.refills,
            b.empty_grams,
        ))
    });
    weights
}
