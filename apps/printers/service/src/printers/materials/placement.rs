//! Fence conditional inventory actions against the saved Machines evidence.

use std::sync::Arc;
use std::time::Instant;

use prism3d_contracts::host::identity_v1::{Action, Admission, Caller, IdentityError};
use prism3d_contracts::machines::materials_v1::ReportedTag;
use prism3d_contracts::machines::readiness_v1::{
    FilamentPlacementGrant, MachinesPlacementAccess, PlacementCheck, PlacementError, PlacementHold,
    PlacementOperation, PlacementReader, PlacementReport, PlacementReview, PlacementSnapshot,
    PlacementState, PlacementTarget,
};
use sea_query::{Expr, ExprTrait, PostgresQueryBuilder, Query};
use sea_query_sqlx::SqlxBinder;
use sqlx::{AssertSqlSafe, PgConnection, PgPool};
use uuid::Uuid;

use crate::permissions::{Access, Authority, GrantHold};

use super::feed::{Presence, STREAM};
use super::positions::{FALLBACK, MachineRow, SlotRow, slot_rows};

pub struct PlacementPort {
    pool: PgPool,
    identity: Arc<dyn Authority>,
    access: MachinesPlacementAccess,
}

impl PlacementPort {
    pub fn new(
        pool: PgPool,
        identity: Arc<dyn Authority>,
        access: MachinesPlacementAccess,
    ) -> Self {
        Self {
            pool,
            identity,
            access,
        }
    }

    async fn authorize(
        &self,
        grant: &FilamentPlacementGrant,
        caller: &Caller,
        target: &PlacementTarget,
    ) -> Result<(), PlacementError> {
        self.access.authorize(grant)?;
        for action in actions(target) {
            match self.identity.authorize(caller, action).await {
                Ok(Admission::Profile(_)) => {}
                Err(IdentityError::Unavailable) => return Err(PlacementError::Unavailable),
                _ => return Err(PlacementError::Forbidden),
            }
        }
        Ok(())
    }

    async fn hold_authority(
        &self,
        caller: &Caller,
        target: &PlacementTarget,
    ) -> Result<GrantHold, PlacementError> {
        // Keep these Host proofs through the inventory commit. Equipment edits
        // take their Host fence before touching Machines rows too.
        match self
            .identity
            .hold(caller, &actions(target))
            .await
            .map_err(unavailable)?
        {
            Some((Access::Member { .. } | Access::Admin { .. }, hold)) => Ok(hold),
            _ => Err(PlacementError::Forbidden),
        }
    }
}

fn actions(target: &PlacementTarget) -> [Action; 2] {
    [
        Action::MaintainInventory,
        Action::Assign {
            machine: target.machine,
        },
    ]
}

impl PlacementReader for PlacementPort {
    fn current_placement<'a>(
        &'a self,
        grant: &'a FilamentPlacementGrant,
        caller: &'a Caller,
        target: &'a PlacementTarget,
    ) -> PlacementOperation<'a, PlacementReview> {
        Box::pin(async move {
            self.authorize(grant, caller, target).await?;
            let mut tx = super::read_snapshot(&self.pool)
                .await
                .map_err(unavailable)?;
            let checked_at = Instant::now();
            let snapshot = snapshot(&mut tx, target)
                .await?
                .ok_or(PlacementError::TargetMissing)?;
            tx.commit().await.map_err(unavailable)?;
            self.access.review(snapshot, checked_at)
        })
    }

    fn hold_placement<'a>(
        &'a self,
        grant: &'a FilamentPlacementGrant,
        caller: &'a Caller,
        check: PlacementCheck<'a>,
    ) -> PlacementOperation<'a, PlacementHold> {
        Box::pin(async move {
            self.authorize(grant, caller, check.destination).await?;
            let authority = self.hold_authority(caller, check.destination).await?;
            let mut tx = self.pool.begin().await.map_err(unavailable)?;
            lock_placement(&mut tx).await.map_err(unavailable)?;
            let snapshot = snapshot(&mut tx, check.destination).await?;
            self.access
                .fence(check, snapshot.as_ref(), Instant::now(), (tx, authority))
        })
    }
}

async fn lock_placement(db: &mut PgConnection) -> sqlx::Result<()> {
    // Unlike a row lock, this also orders creation of a first attached report,
    // serial transfer and printer removal. Refuse to queue behind a writer.
    // ast-grep-ignore: owner-handwritten-query
    sqlx::query("lock table printers, printer_positions in share mode nowait")
        .execute(db)
        .await?;
    Ok(())
}

fn unavailable(error: sqlx::Error) -> PlacementError {
    tracing::warn!(%error, "Machines placement evidence unavailable");
    PlacementError::Unavailable
}

#[derive(sqlx::FromRow)]
struct MachinePlacement {
    #[sqlx(flatten)]
    machine: MachineRow,
    connection_revision: Uuid,
    placement_revision: Uuid,
}

async fn snapshot(
    db: &mut PgConnection,
    target: &PlacementTarget,
) -> Result<Option<PlacementSnapshot>, PlacementError> {
    let id = Uuid::from(target.machine);
    let (sql, args) = Query::select()
        .columns(MachineRow::COLUMNS)
        .columns(["connection_revision", "placement_revision"])
        .from("printers")
        .and_where(Expr::col("id").eq(id))
        .build_sqlx(PostgresQueryBuilder);
    let Some(machine): Option<MachinePlacement> = sqlx::query_as_with(AssertSqlSafe(sql), args)
        .fetch_optional(&mut *db)
        .await
        .map_err(unavailable)?
    else {
        return Ok(None);
    };
    let slots = slot_rows(db, Some(id)).await.map_err(unavailable)?;
    let address = TargetSlot::from_target(target)?;
    let Some(state) = address.state(&slots)? else {
        return Ok(None);
    };
    let (sql, args) = Query::select()
        .column("generation")
        .from(STREAM)
        .and_where(Expr::col("singleton"))
        .build_sqlx(PostgresQueryBuilder);
    let generation: Uuid = sqlx::query_scalar_with(AssertSqlSafe(sql), args)
        .fetch_one(db)
        .await
        .map_err(unavailable)?;
    Ok(Some(PlacementSnapshot {
        target: target.clone(),
        configuration: machine.connection_revision.into(),
        revision: address
            .revision(generation, machine.placement_revision, &slots)
            .into(),
        availability: machine.machine.availability(),
        state,
    }))
}

struct TargetSlot<'a> {
    key: &'a str,
    serial: Option<&'a str>,
    number: i32,
}

impl<'a> TargetSlot<'a> {
    fn from_target(target: &'a PlacementTarget) -> Result<Self, PlacementError> {
        let position = &target.position;
        Ok(Self {
            key: position.holder.as_ref(),
            serial: position.unit_serial.as_ref().map(AsRef::as_ref),
            number: i32::try_from(position.slot.get()).map_err(|error| {
                tracing::debug!(slot = %position.slot, %error, "placement slot is outside the stored range");
                PlacementError::TargetMissing
            })?,
        })
    }

    fn matches(&self, row: &SlotRow) -> bool {
        row.holder == self.key && row.position == self.number
    }

    fn external_slot(&self) -> bool {
        self.number == 1
    }

    fn state(&self, slots: &[SlotRow]) -> Result<Option<PlacementState>, PlacementError> {
        if let Some(row) = slots.iter().find(|row| row.attached && self.matches(row)) {
            return self.attached_state(row);
        }
        let fallback = self.key == FALLBACK
            && self.serial.is_none()
            && self.external_slot()
            && slots.iter().all(|row| !row.attached);
        Ok(fallback.then_some(PlacementState::ManualExternal))
    }

    fn attached_state(&self, row: &SlotRow) -> Result<Option<PlacementState>, PlacementError> {
        if row.ambiguous_holder {
            return Err(PlacementError::Unavailable);
        }
        if row.unit_serial.as_deref() != self.serial {
            return Ok(None);
        }
        let Some(report) = placement_report(row.presence()) else {
            return Ok(None);
        };
        Ok(if row.unit_id.is_some() {
            Some(PlacementState::AttachedAms(report))
        } else {
            self.external_slot()
                .then_some(PlacementState::AttachedExternal(report))
        })
    }

    fn revision(&self, generation: Uuid, machine_revision: Uuid, slots: &[SlotRow]) -> Uuid {
        let mut tokens = Vec::with_capacity(16 * (slots.len() + 1));
        tokens.extend_from_slice(generation.as_bytes());
        // Ordered UUIDs retain the history of topology changes and detached
        // rows. Sibling spool-only changes need not invalidate this review.
        for row in slots {
            tokens.extend_from_slice(row.topology_revision.as_bytes());
            if self.matches(row) {
                tokens.extend_from_slice(row.placement_revision.as_bytes());
            }
        }
        Uuid::new_v5(&machine_revision, &tokens)
    }
}

fn placement_report(presence: Presence) -> Option<PlacementReport> {
    match presence {
        Presence::Loaded(tag) => Some(PlacementReport::Loaded {
            tag: tag.map(|(kind, value)| ReportedTag { kind, value }),
        }),
        Presence::Empty => Some(PlacementReport::Empty),
        Presence::Unreported => Some(PlacementReport::Unreported),
        Presence::Detached => None,
    }
}

#[cfg(test)]
mod tests;
