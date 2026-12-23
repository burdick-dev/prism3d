use std::num::NonZeroU32;

use chrono::{DateTime, Utc};
use prism3d_contracts::machines::{
    Position,
    readiness_v1::{PlacementError, PlacementTarget},
};
use sqlx::{PgExecutor, PgPool};
use uuid::Uuid;

/// Exact Filament-local selector associated with a Machines display slot.
#[derive(sqlx::FromRow)]
pub(crate) struct SelectedSlot {
    pub place_id: Uuid,
    pub code: String,
    printer_id: Uuid,
    holder: String,
    unit_serial: Option<String>,
    position: i32,
    unit_id: Option<i32>,
    pub(super) seen_at: Option<DateTime<Utc>>,
}

macro_rules! select_slot {
    ($clause:literal) => {
        concat!(
            "select d.place_id, p.code, d.printer_id, d.holder, d.unit_serial, d.position, d.unit_id, d.seen_at
             from filament_slot_display d join places p on p.id = d.place_id ",
            $clause
        )
    };
}

impl SelectedSlot {
    pub(crate) async fn by_code(
        db: impl PgExecutor<'_>,
        code: &str,
        position: Option<i32>,
    ) -> Result<Option<Self>, sqlx::Error> {
        sqlx::query_as(select_slot!(
            "where p.code = $1 and ((d.unit_id is null and $2::int is null)
             or (d.unit_id is not null and d.position = $2))"
        ))
        .bind(code)
        .bind(position)
        .fetch_optional(db)
        .await
    }

    pub(crate) async fn by_slot(
        db: impl PgExecutor<'_>,
        machine: Uuid,
        unit: Option<i32>,
        slot: Option<i32>,
        holder: Option<&str>,
    ) -> Result<Option<Self>, sqlx::Error> {
        sqlx::query_as(select_slot!(
            "where d.printer_id = $1 and d.unit_id is not distinct from $2
               and (($2::int is not null and d.position = $3)
                    or ($2 is null and d.holder = coalesce($4, 'external') and d.position = 1))"
        ))
        .bind(machine)
        .bind(unit)
        .bind(slot)
        .bind(holder)
        .fetch_optional(db)
        .await
    }

    pub(crate) async fn all(db: &PgPool) -> Result<Vec<Self>, sqlx::Error> {
        sqlx::query_as(select_slot!("order by d.place_id, d.position"))
            .fetch_all(db)
            .await
    }

    pub(super) fn target(&self) -> Result<PlacementTarget, PlacementError> {
        Ok(PlacementTarget {
            machine: self.printer_id.into(),
            position: Position {
                holder: self.holder.as_str().try_into().map_err(invalid_target)?,
                unit_serial: self
                    .unit_serial
                    .as_deref()
                    .map(TryInto::try_into)
                    .transpose()
                    .map_err(invalid_target)?,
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

fn invalid_target(error: impl std::fmt::Debug) -> PlacementError {
    tracing::debug!(?error, "invalid position in the Filament projection");
    PlacementError::Unavailable
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_damaged_projection_cannot_become_a_machine_target() {
        let mut selected = SelectedSlot {
            place_id: Uuid::new_v4(),
            code: "ABC".into(),
            printer_id: Uuid::new_v4(),
            holder: "ams:0".into(),
            unit_serial: Some(" ".into()),
            position: 1,
            unit_id: Some(0),
            seen_at: None,
        };
        assert_eq!(selected.target(), Err(PlacementError::Unavailable));
        selected.unit_serial = None;
        selected.holder.clear();
        assert_eq!(selected.target(), Err(PlacementError::Unavailable));
        selected.holder = "ams:0".into();
        selected.position = 0;
        assert_eq!(selected.target(), Err(PlacementError::Unavailable));
    }
}
