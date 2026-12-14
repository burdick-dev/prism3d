//! Step 1, File: what the file holds, and the currency its prices are in.

use rust_decimal::Decimal;
use serde::Serialize;

use super::filaments;
use crate::import::ImportedSpool;
use crate::import::Source;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct FileSummary {
    pub source: Source,
    pub spools: usize,
    /// Filaments, grouped as step 2 groups them, counting every spool in the file.
    pub filaments: usize,
    /// Spools the file marks used up or archived, or with nothing left.
    pub used_up: usize,
    /// Their ids in the file, so the screen can count what Import adds when they are left out.
    pub used_up_ids: Vec<String>,
    pub prices: Prices,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Prices {
    /// Spools with a price.
    pub priced: usize,
    /// Of those, the ones whose currency the file does not give.
    pub without_currency: usize,
    /// The currency the file gives most often, upper case, to preset the currency of prices
    /// without one; the first in the file on a tie. `None` when it gives none.
    pub currency: Option<String>,
}

pub(super) fn summary(source: Source, spools: &[ImportedSpool]) -> FileSummary {
    let priced: Vec<&ImportedSpool> = spools
        .iter()
        .filter(|spool| spool.price.is_some())
        .collect();
    let used_up_ids: Vec<String> = spools
        .iter()
        .filter(|spool| finished(spool))
        .map(|spool| spool.source_id.clone())
        .collect();
    FileSummary {
        source,
        spools: spools.len(),
        filaments: filaments::groups(spools, |_| true).len(),
        used_up: used_up_ids.len(),
        used_up_ids,
        prices: Prices {
            priced: priced.len(),
            without_currency: priced
                .iter()
                .filter(|spool| spool.currency.is_none())
                .count(),
            currency: most_common(
                spools
                    .iter()
                    .filter_map(|spool| spool.currency.as_deref().map(str::to_ascii_uppercase)),
            ),
        },
    }
}

/// Whether the file marks the spool used up, or says it has nothing left.
pub(crate) fn finished(spool: &ImportedSpool) -> bool {
    spool.used_up
        || spool
            .remaining_grams
            .is_some_and(|left| left <= Decimal::ZERO)
}

/// The value that comes most often, the first of them on a tie.
pub(super) fn most_common<T: PartialEq>(values: impl Iterator<Item = T>) -> Option<T> {
    let mut counted: Vec<(T, usize)> = Vec::new();
    for value in values {
        match counted.iter_mut().find(|(known, _)| *known == value) {
            Some((_, count)) => *count += 1,
            None => counted.push((value, 1)),
        }
    }
    let most = counted.iter().map(|(_, count)| *count).max()?;
    counted
        .into_iter()
        .find(|(_, count)| *count == most)
        .map(|(value, _)| value)
}
