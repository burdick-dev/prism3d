//! Fence conditional inventory actions against the saved Machines evidence.

use std::num::NonZeroU32;
use std::sync::Arc;
use std::time::Instant;

use prism3d_contracts::host::identity_v1::{Action, Admission, Caller, IdentityError};
use prism3d_contracts::machines::materials_v1::ReportedTag;
use prism3d_contracts::machines::readiness_v1::{
    FilamentPlacementGrant, MachinesPlacementAccess, PlacementCheck, PlacementError, PlacementHold,
    PlacementOperation, PlacementReader, PlacementReport, PlacementReview, PlacementSnapshot,
    PlacementState, PlacementTarget,
};
use sqlx::{PgConnection, PgPool};
use uuid::Uuid;

use crate::permissions::{Access, Authority};

use super::feed::Presence;
use super::positions::{FALLBACK, MachineRow, slot_rows};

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
        db: &mut PgConnection,
        caller: &Caller,
        target: &PlacementTarget,
    ) -> Result<(), PlacementError> {
        // Keep these Host proofs through the inventory commit. Equipment edits
        // take their Host fence before touching Machines rows too.
        for action in actions(target) {
            let held = self
                .identity
                .hold(db, caller, action)
                .await
                .map_err(unavailable)?;
            if !matches!(held, Some(Access::Member { .. } | Access::Admin { .. })) {
                return Err(PlacementError::Forbidden);
            }
        }
        Ok(())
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
            let mut tx = self
                .pool
                .begin_with("begin isolation level repeatable read read only")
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
            let mut tx = self.pool.begin().await.map_err(unavailable)?;
            self.hold_authority(&mut tx, caller, check.destination)
                .await?;
            // Unlike a row lock, this also orders creation of a first attached
            // report, serial transfer from another machine and printer removal.
            // Do not queue a save behind a writer already touching these tables.
            sqlx::query("lock table printers, printer_positions in share mode nowait")
                .execute(&mut *tx)
                .await
                .map_err(unavailable)?;
            let snapshot = snapshot(&mut tx, check.destination).await?;
            self.access
                .fence(check, snapshot.as_ref(), Instant::now(), tx)
        })
    }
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
    let Some(machine): Option<MachinePlacement> = sqlx::query_as(
        "select id, name, model, connection_revision, placement_revision, status, job_state
         from printers where id = $1",
    )
    .bind(id)
    .fetch_optional(&mut *db)
    .await
    .map_err(unavailable)?
    else {
        return Ok(None);
    };
    let slots = slot_rows(db, Some(id)).await.map_err(unavailable)?;
    let key = target.position.holder.as_ref();
    let slot =
        i32::try_from(target.position.slot.get()).map_err(|_| PlacementError::TargetMissing)?;
    let serial = target.position.unit_serial.as_ref().map(AsRef::as_ref);
    let current = slots
        .iter()
        .find(|r| r.holder == key && r.position == slot && r.attached);
    let state = match current {
        Some(row) if row.ambiguous_holder => return Err(PlacementError::Unavailable),
        Some(row) if row.unit_serial.as_deref() == serial => {
            let report = match row.presence() {
                Presence::Loaded(tag) => PlacementReport::Loaded {
                    tag: tag.map(|(kind, value)| ReportedTag { kind, value }),
                },
                Presence::Empty => PlacementReport::Empty,
                Presence::Unreported => PlacementReport::Unreported,
                Presence::Detached => return Ok(None),
            };
            if row.unit_id.is_some() {
                PlacementState::AttachedAms(report)
            } else if target.position.slot == NonZeroU32::MIN {
                PlacementState::AttachedExternal(report)
            } else {
                return Ok(None);
            }
        }
        None if key == FALLBACK
            && serial.is_none()
            && target.position.slot == NonZeroU32::MIN
            && slots.iter().all(|row| !row.attached) =>
        {
            PlacementState::ManualExternal
        }
        _ => return Ok(None),
    };
    let generation: Uuid =
        sqlx::query_scalar("select generation from machine_material_stream where singleton")
            .fetch_one(db)
            .await
            .map_err(unavailable)?;
    let mut tokens = Vec::with_capacity(16 * (slots.len() + 1));
    tokens.extend_from_slice(generation.as_bytes());
    // Ordered UUIDs retain the history of topology changes and detached rows.
    // Sibling slots need not invalidate this review for spool-only changes.
    for row in &slots {
        tokens.extend_from_slice(row.topology_revision.as_bytes());
        if row.holder == key && row.position == slot {
            tokens.extend_from_slice(row.placement_revision.as_bytes());
        }
    }
    let revision = Uuid::new_v5(&machine.placement_revision, &tokens);
    Ok(Some(PlacementSnapshot {
        target: target.clone(),
        configuration: machine.connection_revision.into(),
        revision: revision.into(),
        availability: machine.machine.availability(),
        state,
    }))
}

#[cfg(test)]
mod tests;
