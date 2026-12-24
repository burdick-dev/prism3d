use std::num::NonZeroU32;

use chrono::{DateTime, Utc};
use prism3d_contracts::machines::{
    Position,
    readiness_v1::{PlacementError, PlacementTarget},
};
use sea_query::{
    BinOper, Expr, ExprTrait, Func, JoinType, Order, PostgresQueryBuilder, Query, SelectStatement,
};
use sea_query_sqlx::SqlxBinder;
use sqlx::{AssertSqlSafe, PgExecutor, PgPool};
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

fn select_slot() -> SelectStatement {
    Query::select()
        .columns(
            [
                "place_id",
                "printer_id",
                "holder",
                "unit_serial",
                "position",
                "unit_id",
                "seen_at",
            ]
            .map(|column| ("d", column)),
        )
        .column(("p", "code"))
        .from_as("filament_slot_display", "d")
        .join_as(
            JoinType::InnerJoin,
            "places",
            "p",
            Expr::col(("p", "id")).equals(("d", "place_id")),
        )
        .take()
}

impl SelectedSlot {
    pub(crate) async fn by_code(
        db: impl PgExecutor<'_>,
        code: &str,
        position: Option<i32>,
    ) -> Result<Option<Self>, sqlx::Error> {
        let unit = Expr::col(("d", "unit_id"));
        let holder = unit.clone().is_null().and(Expr::val(position).is_null());
        let slot = unit
            .is_not_null()
            .and(Expr::col(("d", "position")).eq(position));
        let (sql, args) = select_slot()
            .and_where(Expr::col(("p", "code")).eq(code))
            .and_where(holder.or(slot))
            .build_sqlx(PostgresQueryBuilder);
        sqlx::query_as_with(AssertSqlSafe(sql), args)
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
        let position = Expr::col(("d", "position"));
        let ams = Expr::val(unit).is_not_null().and(position.clone().eq(slot));
        let external = Expr::val(unit)
            .is_null()
            .and(
                Expr::col(("d", "holder"))
                    .eq(Func::coalesce([Expr::val(holder), Expr::val("external")])),
            )
            .and(position.eq(1_i32));
        let (sql, args) = select_slot()
            .and_where(Expr::col(("d", "printer_id")).eq(machine))
            .and_where(
                Expr::col(("d", "unit_id")).binary(BinOper::Custom("IS NOT DISTINCT FROM"), unit),
            )
            .and_where(ams.or(external))
            .build_sqlx(PostgresQueryBuilder);
        sqlx::query_as_with(AssertSqlSafe(sql), args)
            .fetch_optional(db)
            .await
    }

    pub(crate) async fn all(db: &PgPool) -> Result<Vec<Self>, sqlx::Error> {
        let (sql, args) = select_slot()
            .order_by(("d", "place_id"), Order::Asc)
            .order_by(("d", "position"), Order::Asc)
            .build_sqlx(PostgresQueryBuilder);
        sqlx::query_as_with(AssertSqlSafe(sql), args)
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
