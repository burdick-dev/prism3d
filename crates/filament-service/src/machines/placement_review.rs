use std::{num::NonZeroU32, sync::Arc, time::Instant};

use axum::http::HeaderMap;
use chrono::{DateTime, Utc};
use prism3d_contracts::{
    host::identity_v1::Caller,
    machines::{
        Position,
        materials_v1::{HolderPresence, SlotReport},
        readiness_v1::{
            PlacementCheck, PlacementError, PlacementHold, PlacementRequirement, PlacementReview,
            PlacementTarget,
        },
    },
};
use sqlx::{PgExecutor, PgPool};
use uuid::Uuid;

use super::{Machines, occupancy};
use crate::{AppState, Failure, history::Change};

#[derive(sqlx::FromRow)]
pub(crate) struct SelectedSlot {
    pub place_id: Uuid,
    pub code: String,
    printer_id: Uuid,
    holder: String,
    unit_serial: Option<String>,
    position: i32,
    unit_id: Option<i32>,
    seen_at: Option<DateTime<Utc>>,
}

impl SelectedSlot {
    pub(crate) async fn by_code(
        db: impl PgExecutor<'_>,
        code: &str,
        position: Option<i32>,
    ) -> Result<Option<Self>, sqlx::Error> {
        sqlx::query_as(
            "select d.place_id, p.code, d.printer_id, d.holder, d.unit_serial, d.position, d.unit_id, d.seen_at
             from filament_slot_display d join places p on p.id = d.place_id
             where p.code = $1 and ((d.unit_id is null and $2::int is null) or d.position = $2)",
        )
        .bind(code).bind(position).fetch_optional(db).await
    }

    pub(crate) async fn by_slot(
        db: impl PgExecutor<'_>,
        machine: Uuid,
        unit: Option<i32>,
        slot: Option<i32>,
        holder: Option<&str>,
    ) -> Result<Option<Self>, sqlx::Error> {
        sqlx::query_as(
            "select d.place_id, p.code, d.printer_id, d.holder, d.unit_serial, d.position, d.unit_id, d.seen_at
             from filament_slot_display d join places p on p.id = d.place_id where d.printer_id = $1
               and d.unit_id is not distinct from $2
               and (($2::int is not null and d.position = $3)
                    or ($2 is null and d.holder = coalesce($4, 'external') and d.position = 1))",
        )
        .bind(machine).bind(unit).bind(slot).bind(holder).fetch_optional(db).await
    }

    pub(crate) async fn all(db: &PgPool) -> Result<Vec<Self>, sqlx::Error> {
        sqlx::query_as(
            "select d.place_id, p.code, d.printer_id, d.holder, d.unit_serial, d.position, d.unit_id, d.seen_at
             from filament_slot_display d join places p on p.id = d.place_id order by d.place_id, d.position",
        ).fetch_all(db).await
    }

    pub(crate) fn target(&self) -> Result<PlacementTarget, PlacementError> {
        Ok(PlacementTarget {
            machine: self.printer_id.into(),
            position: Position {
                holder: self
                    .holder
                    .as_str()
                    .try_into()
                    .map_err(|_| PlacementError::Unavailable)?,
                unit_serial: self
                    .unit_serial
                    .as_deref()
                    .map(TryInto::try_into)
                    .transpose()
                    .map_err(|_| PlacementError::Unavailable)?,
                slot: u32::try_from(self.position)
                    .ok()
                    .and_then(NonZeroU32::new)
                    .ok_or(PlacementError::Unavailable)?,
            },
        })
    }

    pub(crate) fn inventory_position(&self) -> Option<i32> {
        self.unit_id.map(|_| self.position)
    }
}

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
        crate::displace::lock(tx, self.selected.place_id).await?;
        let target = self.selected.target().map_err(rejected)?;
        let mapped = occupancy::active_place(&mut **tx, target.machine, &target.position).await?;
        let occupants = occupants(&mut **tx, &self.selected, true).await?;
        if mapped == Some(self.selected.place_id) && occupants == self.occupants {
            Ok(())
        } else {
            Err(rejected(PlacementError::Changed))
        }
    }

    pub(crate) async fn commit(self, tx: Change<'static>) -> Result<(), Failure> {
        commit_placement(tx, self.hold).await.map_err(rejected)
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
        for (index, slot) in selected.iter().enumerate() {
            tokens[index] = self.issue_review(pool, caller, slot, &snapshot).await.ok();
        }
        tokens
    }

    async fn issue_review(
        &self,
        pool: &PgPool,
        caller: &Caller,
        selected: &SelectedSlot,
        snapshot: &[prism3d_contracts::machines::materials_v1::CurrentMachine],
    ) -> Result<Uuid, PlacementError> {
        let target = selected.target()?;
        let review = self
            .placement
            .current_placement(&self.placement_grant, caller, &target)
            .await?;
        screen_matches(snapshot, &review, selected.seen_at)?;
        let occupants = occupants(pool, selected, false)
            .await
            .map_err(|_| PlacementError::Unavailable)?;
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

async fn occupants(
    db: impl PgExecutor<'_>,
    selected: &SelectedSlot,
    lock: bool,
) -> Result<Vec<Uuid>, sqlx::Error> {
    let query = if lock {
        "select id from spools where place_id = $1 and position is not distinct from $2
         and archived_at is null and removed_at is null and not on_order order by number for update"
    } else {
        "select id from spools where place_id = $1 and position is not distinct from $2
         and archived_at is null and removed_at is null and not on_order order by number"
    };
    sqlx::query_scalar(query)
        .bind(selected.place_id)
        .bind(selected.inventory_position())
        .fetch_all(db)
        .await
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
            tx.rollback()
                .await
                .map_err(|_| PlacementError::Unavailable)?;
            return Err(error);
        }
        let outcome = tx.commit().await.map_err(|_| PlacementError::Unavailable);
        drop(hold);
        outcome
    })
    .await
    .map_err(|_| PlacementError::Unavailable)?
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
