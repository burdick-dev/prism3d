use std::{collections::HashMap, sync::Arc, time::Instant};

use axum::http::HeaderMap;
use chrono::{DateTime, Utc};
use prism3d_contracts::{
    host::identity_v1::Caller,
    machines::{
        materials_v1::{HolderPresence, SlotReport},
        readiness_v1::{
            PlacementCheck, PlacementError, PlacementHold, PlacementRequirement, PlacementReview,
            PlacementTarget,
        },
    },
};
use sea_query::{
    BinOper, Expr, ExprTrait, Order, PostgresQueryBuilder, Query, SelectStatement,
    extension::postgres::PgFunc,
};
use sea_query_sqlx::SqlxBinder;
use sqlx::AssertSqlSafe;
use sqlx::PgPool;
use uuid::Uuid;

use super::{Machines, SelectedSlot, occupancy};
use crate::{AppState, Failure, history::Change};

pub(super) struct ScreenReview {
    place: Uuid,
    seen_at: Option<DateTime<Utc>>,
    occupants: Vec<Uuid>,
    review: Arc<PlacementReview>,
}

pub(crate) fn review_header(headers: &HeaderMap) -> Option<Uuid> {
    headers
        .get("x-filament-placement-review")?
        .to_str()
        .ok()?
        .parse()
        .ok()
}

pub(crate) struct HeldPlacement {
    selected: SelectedSlot,
    hold: PlacementHold,
    occupants: Vec<Uuid>,
}

impl HeldPlacement {
    pub(crate) async fn check_local(&mut self, tx: &mut Change<'_>) -> Result<(), Failure> {
        let target = self.selected.target().map_err(rejected)?;
        let occupants = lock_destination(
            tx,
            &target,
            self.selected.place_id,
            self.selected.inventory_position(),
        )
        .await?;
        if occupants.as_ref() == Some(&self.occupants) {
            Ok(())
        } else {
            Err(rejected(PlacementError::Changed))
        }
    }

    pub(crate) async fn finish<T>(
        self,
        tx: Change<'static>,
        result: Result<T, Failure>,
    ) -> Result<T, Failure> {
        match result {
            Ok(value) => {
                commit_placement(tx, self.hold).await.map_err(rejected)?;
                Ok(value)
            }
            Err(error) => {
                rollback_placement(tx, self.hold).await.map_err(rejected)?;
                Err(error)
            }
        }
    }

    pub(crate) fn selected(&self) -> &SelectedSlot {
        &self.selected
    }
}

impl Machines {
    pub(crate) async fn hold(
        &self,
        caller: &Caller,
        target: &PlacementTarget,
        reviewed: &PlacementReview,
        requirement: PlacementRequirement<'_>,
    ) -> Result<PlacementHold, PlacementError> {
        self.placement
            .hold_placement(
                &self.placement_grant,
                caller,
                PlacementCheck {
                    destination: target,
                    reviewed,
                    requirement,
                },
            )
            .await
    }

    pub(crate) async fn screen_hold(
        &self,
        caller: &Caller,
        selected: SelectedSlot,
        requirement: PlacementRequirement<'_>,
        token: Option<Uuid>,
        expected_time: Option<Option<DateTime<Utc>>>,
    ) -> Result<HeldPlacement, Failure> {
        let target = selected.target().map_err(rejected)?;
        let (review, seen_at, occupants) = self
            .saved_review(token, selected.place_id)
            .await
            .map_err(rejected)?;
        if review.snapshot().target != target
            || expected_time.is_some_and(|expected| expected != seen_at)
        {
            return Err(rejected(PlacementError::Changed));
        }
        let hold = self
            .hold(caller, &target, &review, requirement)
            .await
            .map_err(rejected)?;
        Ok(HeldPlacement {
            selected,
            hold,
            occupants,
        })
    }

    async fn saved_review(
        &self,
        token: Option<Uuid>,
        place: Uuid,
    ) -> Result<(Arc<PlacementReview>, Option<DateTime<Utc>>, Vec<Uuid>), PlacementError> {
        let reviews = self.reviews.lock().await;
        let review = token
            .and_then(|token| reviews.get(&token))
            .ok_or(PlacementError::Expired)?;
        if review.place != place {
            return Err(PlacementError::Changed);
        }
        Ok((
            Arc::clone(&review.review),
            review.seen_at,
            review.occupants.clone(),
        ))
    }

    pub(crate) async fn screen_reviews(
        &self,
        pool: &PgPool,
        caller: &Caller,
        selected: &[SelectedSlot],
    ) -> Vec<Option<Uuid>> {
        let mut tokens = vec![None; selected.len()];
        if selected.is_empty() {
            return tokens;
        }
        let Ok(snapshot) = self.materials.current(&self.materials_grant).await else {
            return tokens;
        };
        let Ok(local) = preview_occupants(pool, selected).await else {
            return tokens;
        };
        for (index, slot) in selected.iter().enumerate() {
            let occupants = local
                .get(&(slot.place_id, slot.inventory_position()))
                .cloned()
                .unwrap_or_default();
            tokens[index] = self
                .issue_review(caller, slot, &snapshot, occupants)
                .await
                .ok();
        }
        tokens
    }

    async fn issue_review(
        &self,
        caller: &Caller,
        selected: &SelectedSlot,
        snapshot: &[prism3d_contracts::machines::materials_v1::CurrentMachine],
        occupants: Vec<Uuid>,
    ) -> Result<Uuid, PlacementError> {
        let target = selected.target()?;
        let review = self
            .placement
            .current_placement(&self.placement_grant, caller, &target)
            .await?;
        screen_matches(snapshot, &review, selected.seen_at)?;
        let mut reviews = self.reviews.lock().await;
        let now = Instant::now();
        reviews.retain(|_, saved| saved.review.expires_at() > now);
        if reviews.len() >= 4096 {
            return Err(PlacementError::Unavailable);
        }
        let token = Uuid::new_v4();
        reviews.insert(
            token,
            ScreenReview {
                place: selected.place_id,
                seen_at: selected.seen_at,
                occupants,
                review: Arc::new(review),
            },
        );
        Ok(token)
    }
}

/// The v1 and screen writers share the local transaction's exact slot and
/// ordered-occupants check, including when there is no occupant row to lock.
pub(crate) async fn lock_destination(
    tx: &mut Change<'_>,
    target: &PlacementTarget,
    place: Uuid,
    position: Option<i32>,
) -> Result<Option<Vec<Uuid>>, sqlx::Error> {
    crate::displace::lock(tx, place).await?;
    let mapped = occupancy::active_place(&mut **tx, target.machine, &target.position).await?;
    if mapped != Some(place) {
        return Ok(None);
    }
    let (sql, args) = active_occupants()
        .column("id")
        .and_where(Expr::col("place_id").eq(place))
        .and_where(Expr::col("position").binary(BinOper::Custom("IS NOT DISTINCT FROM"), position))
        .order_by("number", Order::Asc)
        .lock_exclusive()
        .build_sqlx(PostgresQueryBuilder);
    sqlx::query_scalar_with(AssertSqlSafe(sql), args)
        .fetch_all(&mut **tx)
        .await
        .map(Some)
}

type BySlot = HashMap<(Uuid, Option<i32>), Vec<Uuid>>;

fn active_occupants() -> SelectStatement {
    Query::select()
        .from("spools")
        .and_where(Expr::col("archived_at").is_null())
        .and_where(Expr::col("removed_at").is_null())
        .and_where(Expr::col("on_order").not())
        .take()
}

async fn preview_occupants(db: &PgPool, selected: &[SelectedSlot]) -> Result<BySlot, sqlx::Error> {
    let places: Vec<_> = selected.iter().map(|slot| slot.place_id).collect();
    let (sql, args) = active_occupants()
        .columns(["place_id", "position"])
        .expr(Expr::cust("array_agg(id order by number)"))
        .and_where(Expr::col("place_id").eq(PgFunc::any(places)))
        .group_by_columns(["place_id", "position"])
        .build_sqlx(PostgresQueryBuilder);
    let rows: Vec<(Uuid, Option<i32>, Vec<Uuid>)> = sqlx::query_as_with(AssertSqlSafe(sql), args)
        .fetch_all(db)
        .await?;
    Ok(rows
        .into_iter()
        .map(|(place, position, spools)| ((place, position), spools))
        .collect())
}

fn screen_matches(
    snapshot: &[prism3d_contracts::machines::materials_v1::CurrentMachine],
    review: &PlacementReview,
    expected: Option<DateTime<Utc>>,
) -> Result<(), PlacementError> {
    use prism3d_contracts::machines::readiness_v1::{PlacementReport, PlacementState};

    let reviewed = review.snapshot();
    let target = &reviewed.target;
    let machine = snapshot
        .iter()
        .find(|machine| machine.id == target.machine)
        .ok_or(PlacementError::TargetMissing)?;
    let slot = machine
        .holders
        .iter()
        .find(|holder| {
            holder.presence != HolderPresence::Detached && holder.key == target.position.holder
        })
        .and_then(|holder| {
            holder
                .slots
                .iter()
                .find(|slot| slot.position == target.position.slot)
        })
        .ok_or(PlacementError::TargetMissing)?;
    let (seen, report) = match &slot.report {
        SlotReport::Unreported => (None, PlacementReport::Unreported),
        SlotReport::Empty { observed_at } => (Some(*observed_at), PlacementReport::Empty),
        SlotReport::Loaded {
            observed_at,
            details,
        } => (
            Some(*observed_at),
            PlacementReport::Loaded {
                tag: details.tag.clone(),
            },
        ),
    };
    let state_matches = match &reviewed.state {
        PlacementState::ManualExternal => matches!(report, PlacementReport::Unreported),
        PlacementState::AttachedAms(actual) | PlacementState::AttachedExternal(actual) => {
            *actual == report
        }
    };
    if seen == expected && state_matches && machine.availability == reviewed.availability {
        Ok(())
    } else {
        Err(PlacementError::Changed)
    }
}
pub(crate) async fn commit_placement(
    tx: Change<'static>,
    hold: PlacementHold,
) -> Result<(), PlacementError> {
    // If the HTTP task is cancelled after sending COMMIT, the spawned task still owns
    // both resources until PostgreSQL has resolved the transaction.
    tokio::spawn(async move {
        if let Err(error) = hold.check_deadline(Instant::now()) {
            tx.rollback().await.map_err(placement_io)?;
            return Err(error);
        }
        let outcome = tx.commit().await.map_err(placement_io);
        drop(hold);
        outcome
    })
    .await
    .map_err(placement_io)?
}

pub(crate) async fn rollback_placement(
    tx: Change<'static>,
    hold: PlacementHold,
) -> Result<(), PlacementError> {
    tokio::spawn(async move {
        let outcome = tx.rollback().await.map_err(placement_io);
        drop(hold);
        outcome
    })
    .await
    .map_err(placement_io)?
}

fn placement_io(error: impl std::fmt::Display) -> PlacementError {
    tracing::warn!(%error, "could not finish the Filament placement transaction");
    PlacementError::Unavailable
}

pub(crate) fn wired<'a>(
    state: &'a AppState,
    caller: Option<&'a Caller>,
) -> Result<(&'a Machines, &'a Caller), Failure> {
    let machines = state
        .machines
        .as_deref()
        .ok_or_else(|| rejected(PlacementError::Unavailable))?;
    let caller = caller.ok_or(Failure::Forbidden)?;
    Ok((machines, caller))
}

pub(crate) fn rejected(error: PlacementError) -> Failure {
    match error {
        PlacementError::Forbidden => Failure::Forbidden,
        PlacementError::Unavailable => Failure::MachinesUnavailable,
        PlacementError::TagNotReported => Failure::StalePlacementReview(
            "The printer does not read that RFID tag in that slot now. Load the spool there and try again.",
        ),
        _ => Failure::StalePlacementReview(
            "The printer report changed. Close the dialog and choose again.",
        ),
    }
}

pub(crate) async fn local_target(
    pool: &PgPool,
    code: &str,
    position: Option<i32>,
) -> Result<Option<SelectedSlot>, Failure> {
    SelectedSlot::by_code(pool, &crate::places::normal(code), position)
        .await
        .map_err(Failure::from)
}

pub(crate) async fn header_hold(
    state: &AppState,
    caller: Option<&Caller>,
    code: Option<&str>,
    position: Option<i32>,
    token: Uuid,
) -> Result<HeldPlacement, Failure> {
    let (machines, caller) = wired(state, caller)?;
    let code = code.ok_or_else(|| rejected(PlacementError::TargetMissing))?;
    let selected = local_target(&state.pool, code, position)
        .await?
        .ok_or_else(|| rejected(PlacementError::TargetMissing))?;
    machines
        .screen_hold(
            caller,
            selected,
            PlacementRequirement::Unchanged,
            Some(token),
            None,
        )
        .await
}
