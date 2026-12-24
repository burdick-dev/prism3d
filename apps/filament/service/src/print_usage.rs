//! Machines reports a full usage revision. Filament commits attribution and only the stock delta.

use std::num::NonZeroU64;

use prism3d_contracts::{
    filament::{
        ledger_v1::{
            Attribution, Charge, InventoryDelta, Mapping, RevisionDecision, Unassigned, UsageKey,
        },
        stock_v1::{Mass, SpoolId},
    },
    machines::usage_v1::{FeedId, UsageOutcome, UsageRevision},
};
use rust_decimal::{
    Decimal,
    prelude::{FromPrimitive, ToPrimitive},
};
use sqlx::types::Json;
use uuid::Uuid;

use crate::{
    history::Change,
    machines::{CatchUpError, Evidence, SpotEvidence},
    printer_places,
};

mod payload;
mod store;

use payload::Payload;

pub(crate) use store::{find, history_verified, lock};

#[derive(sqlx::FromRow)]
pub(crate) struct Print {
    job_id: Uuid,
    holder: String,
    position: i32,
    spool_id: Option<Uuid>,
    #[sqlx(try_from = "crate::database::Stored<Option<Decimal>>")]
    grams: Option<Decimal>,
    #[sqlx(try_from = "crate::database::Stored<Decimal>")]
    taken: Decimal,
    #[sqlx(try_from = "crate::database::Stored<Option<Decimal>>")]
    charged_net_grams: Option<Decimal>,
    usage_source: Option<Uuid>,
    usage_fact: Option<Uuid>,
    usage_evidence: Option<Json<Payload>>,
    attribution_revision: Option<Uuid>,
    attribution_gap: Option<String>,
}

impl Print {
    pub(crate) fn attribution(&self) -> Result<Attribution, CatchUpError> {
        let source = self.usage_source.ok_or(CatchUpError::Conflict)?;
        let fact = self.usage_fact.ok_or(CatchUpError::Conflict)?;
        let evidence = self.usage_evidence.as_ref().ok_or(CatchUpError::Conflict)?;
        let revision = self.attribution_revision.ok_or(CatchUpError::Conflict)?;
        let mapping = if let Some(spool) = self.spool_id {
            let net = self.charged_net_grams.ok_or(CatchUpError::Conflict)?;
            Mapping::Assigned(self.charge(spool.into(), basis(net)?)?)
        } else {
            Mapping::Unassigned(match self.attribution_gap.as_deref() {
                Some("ambiguous") => Unassigned::AmbiguousOccupancy,
                Some("spool") => Unassigned::MissingSpool,
                _ => Unassigned::MissingOccupancy,
            })
        };
        Ok(Attribution {
            key: UsageKey {
                source: source.into(),
                fact: fact.into(),
            },
            revision: revision.into(),
            evidence: evidence
                .0
                .decode(fact, self.job_id, &self.holder, self.position)?,
            mapping,
        })
    }

    fn charge(&self, spool: SpoolId, basis: NonZeroU64) -> Result<Charge, CatchUpError> {
        Charge::new(
            spool,
            basis,
            self.grams.map(mass).transpose()?,
            mass(self.taken)?,
        )
        .map_err(crate::machines::invalid_evidence)
    }
}

pub(crate) async fn apply(
    tx: &mut Change<'_>,
    source: FeedId,
    fact: &UsageRevision,
) -> Result<(), CatchUpError> {
    let spot = printer_places::number(fact.position.slot.get())?;
    let mut old = find(
        tx,
        UsageKey {
            source,
            fact: fact.fact_id,
        },
    )
    .await?;
    if let Some(prior) = &old {
        let revision = prior
            .attribution()?
            .check_revision(source, fact)
            .map_err(crate::machines::invalid_evidence)?;
        if revision != RevisionDecision::Apply {
            return Ok(());
        }
    } else {
        old = store::find_for_job(
            tx,
            Uuid::from(fact.job_id),
            fact.position.holder.as_ref(),
            spot,
        )
        .await?;
        if old.as_ref().is_some_and(|row| row.usage_source.is_some()) {
            return Err(CatchUpError::Conflict);
        }
    }
    let found = match old.as_ref().and_then(|row| row.spool_id) {
        Some(spool) => Evidence::Assigned(spool),
        None => evidence(tx, fact).await?,
    };
    apply_mapping(tx, source, fact, old.as_ref(), found).await
}

pub(crate) async fn resolve(
    tx: &mut Change<'_>,
    key: UsageKey,
    row: &Print,
    spool: Uuid,
) -> Result<Attribution, CatchUpError> {
    let fact = row.attribution()?.evidence;
    apply_mapping(tx, key.source, &fact, Some(row), Evidence::Assigned(spool)).await?;
    find(tx, key)
        .await?
        .ok_or(CatchUpError::Conflict)?
        .attribution()
}

async fn evidence(tx: &mut Change<'_>, fact: &UsageRevision) -> Result<Evidence, sqlx::Error> {
    let Some(at) = fact.occupancy_observed_at else {
        return Ok(Evidence::MissingOccupancy);
    };
    SpotEvidence {
        machine: fact.machine_id,
        position: &fact.position,
        at,
        tag: fact.tag.as_ref(),
    }
    .resolve(tx, true)
    .await
    .map(|(_, evidence)| evidence)
}

pub(crate) async fn reconcile_unassigned(tx: &mut Change<'_>) -> Result<bool, CatchUpError> {
    // Each newly arrived historical observation queues only the relevant waiters.
    // A mismatch is exhausted on this attempt, without endlessly scanning it.
    const BATCH: u16 = 256;
    let pending = store::pending_reconciliation(tx, BATCH).await?;
    let more = pending.len() == usize::from(BATCH);
    for row in pending {
        let old = row.attribution()?;
        if matches!(
            old.mapping,
            Mapping::Unassigned(Unassigned::MissingOccupancy)
        ) {
            let found = evidence(tx, &old.evidence).await?;
            if !matches!(found, Evidence::MissingOccupancy) {
                apply_mapping(tx, old.key.source, &old.evidence, Some(&row), found).await?;
            }
        }
        store::finish_reconciliation(tx, old.key).await?;
    }
    Ok(more)
}

async fn apply_mapping(
    tx: &mut Change<'_>,
    source: FeedId,
    fact: &UsageRevision,
    old: Option<&Print>,
    mut found: Evidence,
) -> Result<(), CatchUpError> {
    let mut charge = None;
    if let Some(spool) = found.spool() {
        charge = revise_charge(tx, spool, old, fact).await?;
        if charge.is_none() {
            found = Evidence::MissingSpool;
        }
    }
    store::save(tx, source, fact, charge, found).await?;
    Ok(())
}

async fn revise_charge(
    tx: &mut Change<'_>,
    spool: Uuid,
    old: Option<&Print>,
    fact: &UsageRevision,
) -> Result<Option<Charge>, CatchUpError> {
    let retained = old.is_some_and(|row| row.spool_id == Some(spool));
    let stock = store::lock_stock(tx, spool, retained).await?;
    let Some((net, remaining)) = stock else {
        return Ok(None);
    };
    if net.is_zero() && old.is_none_or(|row| row.spool_id.is_none()) {
        return Ok(None);
    }
    let basis = basis(old.and_then(|row| row.charged_net_grams).unwrap_or(net))?;
    let spool_id = SpoolId::from(spool);
    let before = if let Some(old) = old.filter(|row| row.spool_id.is_some()) {
        old.charge(spool_id, basis)?
    } else {
        Charge::new(spool_id, basis, None, Mass(0)).map_err(crate::machines::invalid_evidence)?
    };
    let change = before.revise(reported(fact, basis)?, mass(remaining)?);
    let delta = match change.delta {
        InventoryDelta::None => return Ok(Some(change.charge)),
        InventoryDelta::Deduct(amount) => -grams(amount),
        InventoryDelta::Refund(amount) => grams(amount),
    };
    store::adjust_stock(tx, spool, delta).await?;
    Ok(Some(change.charge))
}

fn reported(fact: &UsageRevision, basis: NonZeroU64) -> Result<Option<Mass>, CatchUpError> {
    if let (Some(_), Some(percents)) = (&fact.tag, fact.percentages) {
        let decimal = |value| Decimal::from_f64(f64::from(value)).ok_or(CatchUpError::Conflict);
        let fraction = (decimal(percents.at_start)? - decimal(percents.latest)?).max(Decimal::ZERO);
        let milligrams = (fraction * Decimal::from(basis.get()) / Decimal::from(100)).round();
        return Ok(Some(Mass(
            milligrams.to_u64().ok_or(CatchUpError::Conflict)?,
        )));
    }
    fact.planned_grams
        .map(f64::from)
        .filter(|weight| fact.outcome == UsageOutcome::Finished && *weight <= 100_000.0)
        .map(|weight| mass(Decimal::from_f64(weight).ok_or(CatchUpError::Conflict)?))
        .transpose()
}

pub(crate) fn mass(grams: Decimal) -> Result<Mass, CatchUpError> {
    (grams * Decimal::from(1000))
        .round()
        .to_u64()
        .map(Mass)
        .ok_or(CatchUpError::Conflict)
}

fn basis(net: Decimal) -> Result<NonZeroU64, CatchUpError> {
    NonZeroU64::new(mass(net)?.0).ok_or(CatchUpError::Conflict)
}

pub(crate) fn grams(mass: Mass) -> Decimal {
    Decimal::from(mass.0) / Decimal::from(1000)
}
