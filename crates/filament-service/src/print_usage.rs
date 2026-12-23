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

use payload::Payload;

/// Serialize receiver updates, deletion/replacement and human attribution.
pub(crate) async fn lock(tx: &mut Change<'_>) -> Result<(), sqlx::Error> {
    sqlx::query("select pg_advisory_xact_lock(hashtext('filament: print usage'))")
        .execute(&mut **tx)
        .await?;
    Ok(())
}

#[derive(sqlx::FromRow)]
pub(crate) struct Print {
    job_id: Uuid,
    holder: String,
    position: i32,
    spool_id: Option<Uuid>,
    grams: Option<Decimal>,
    taken: Decimal,
    charged_net_grams: Option<Decimal>,
    usage_source: Option<Uuid>,
    usage_fact: Option<Uuid>,
    usage_evidence: Option<Json<Payload>>,
    attribution_revision: Option<Uuid>,
    attribution_gap: Option<String>,
}

pub(crate) async fn history_verified(tx: &mut Change<'_>) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar("select not receipts_fenced from filament_inventory_history")
        .fetch_one(&mut **tx)
        .await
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
        .map_err(|_| CatchUpError::Conflict)
    }
}

pub(crate) async fn find(
    db: impl sqlx::PgExecutor<'_>,
    key: UsageKey,
) -> Result<Option<Print>, sqlx::Error> {
    sqlx::query_as("select * from spool_prints where (usage_source, usage_fact) = ($1, $2)")
        .bind(Uuid::from(key.source))
        .bind(Uuid::from(key.fact))
        .fetch_optional(db)
        .await
}

pub(crate) async fn apply(
    tx: &mut Change<'_>,
    source: FeedId,
    fact: &UsageRevision,
) -> Result<(), CatchUpError> {
    let spot = printer_places::number(fact.position.slot.get())?;
    let mut old = find(
        &mut **tx,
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
            .map_err(|_| CatchUpError::Conflict)?;
        if revision != RevisionDecision::Apply {
            return Ok(());
        }
    } else {
        old = sqlx::query_as(
            "select * from spool_prints where (job_id, holder, position) = ($1, $2, $3)",
        )
        .bind(Uuid::from(fact.job_id))
        .bind(fact.position.holder.as_ref())
        .bind(spot)
        .fetch_optional(&mut **tx)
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
    find(&mut **tx, key)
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
    const BATCH: usize = 256;
    let pending: Vec<Print> = sqlx::query_as(
        "select p.* from filament_usage_reconcile q join spool_prints p using (usage_source, usage_fact)
         order by p.created_at, p.job_id, p.holder, p.position limit $1",
    )
    .bind(i64::try_from(BATCH).map_err(|_| CatchUpError::Conflict)?)
    .fetch_all(&mut **tx)
    .await?;
    let more = pending.len() == BATCH;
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
        sqlx::query(
            "delete from filament_usage_reconcile where (usage_source, usage_fact) = ($1, $2)",
        )
        .bind(Uuid::from(old.key.source))
        .bind(Uuid::from(old.key.fact))
        .execute(&mut **tx)
        .await?;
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
    save(tx, source, fact, charge, found).await
}

async fn revise_charge(
    tx: &mut Change<'_>,
    spool: Uuid,
    old: Option<&Print>,
    fact: &UsageRevision,
) -> Result<Option<Charge>, CatchUpError> {
    let stock: Option<(Decimal, Decimal)> = sqlx::query_as(
        "select starting_weight_grams, remaining_weight_grams from spools where id = $1
         and (not on_order and removed_at is null and archived_at is null or $2) for update",
    )
    .bind(spool)
    .bind(old.is_some_and(|row| row.spool_id == Some(spool)))
    .fetch_optional(&mut **tx)
    .await?;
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
        Charge::new(spool_id, basis, None, Mass(0)).map_err(|_| CatchUpError::Conflict)?
    };
    let change = before.revise(reported(fact, basis)?, mass(remaining)?);
    let delta = match change.delta {
        InventoryDelta::None => return Ok(Some(change.charge)),
        InventoryDelta::Deduct(amount) => -grams(amount),
        InventoryDelta::Refund(amount) => grams(amount),
    };
    sqlx::query(
        "update spools set remaining_weight_grams = remaining_weight_grams + $2 where id = $1",
    )
    .bind(spool)
    .bind(delta)
    .execute(&mut **tx)
    .await?;
    Ok(Some(change.charge))
}

async fn save(
    tx: &mut Change<'_>,
    source: FeedId,
    fact: &UsageRevision,
    charge: Option<Charge>,
    evidence: Evidence,
) -> Result<(), CatchUpError> {
    sqlx::query(
        "insert into spool_prints (job_id, holder, position, spool_id, grams, taken, charged_net_grams,
             usage_source, usage_fact, usage_evidence, attribution_revision, attribution_gap, settled, usage_at)
         values ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, gen_random_uuid(), $11, $12, $13)
         on conflict (job_id, holder, position) do update set spool_id = excluded.spool_id,
           grams = excluded.grams, taken = excluded.taken, charged_net_grams = excluded.charged_net_grams,
           usage_source = excluded.usage_source, usage_fact = excluded.usage_fact,
           usage_evidence = excluded.usage_evidence, attribution_revision = excluded.attribution_revision,
           attribution_gap = excluded.attribution_gap, settled = excluded.settled, usage_at = excluded.usage_at",
    )
    .bind(Uuid::from(fact.job_id)).bind(fact.position.holder.as_ref())
    .bind(printer_places::number(fact.position.slot.get())?)
    .bind(charge.map(|charge| Uuid::from(charge.spool())))
    .bind(charge.and_then(Charge::reported).map(grams))
    .bind(charge.map_or(Decimal::ZERO, |charge| grams(charge.deducted())))
    .bind(charge.map(|charge| grams(Mass(charge.original_net_milligrams().get()))))
    .bind(Uuid::from(source)).bind(Uuid::from(fact.fact_id)).bind(Json(Payload::from(fact)))
    .bind(evidence.gap()).bind(fact.outcome != UsageOutcome::InProgress)
    .bind(fact.occupancy_observed_at)
    .execute(&mut **tx).await?;
    Ok(())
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
