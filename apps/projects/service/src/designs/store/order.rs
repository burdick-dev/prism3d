use sea_query::{CommonTableExpression, Expr, ExprTrait, Order, Query, WithClause};
use uuid::Uuid;

use super::{ApiError, DESIGNS, MISSING, expressions};
use crate::database::{Engine, Transaction, query_tx};

pub(super) async fn move_before(
    tx: &mut Transaction<'_>,
    owner: Uuid,
    id: Uuid,
    before: Option<Uuid>,
) -> Result<(), ApiError> {
    if before == Some(id) {
        return Err(ApiError::invalid(
            "Choose a different design to move before.",
        ));
    }
    // Reuse only active slots. Set-aside and completed items keep their places.
    let active = Query::select()
        .columns(["id", "position"])
        .from(DESIGNS)
        .and_where(Expr::col("profile_id").eq(owner))
        .and_where(Expr::col("status").eq("active"))
        .order_by("position", Order::Asc)
        .take();
    let rows: Vec<(Uuid, i64)> = query_tx!(tx, active, query_as_with, fetch_all)?;
    let (mut ids, positions): (Vec<_>, Vec<_>) = rows.into_iter().unzip();
    let from = ids.iter().position(|&item| item == id).ok_or(MISSING)?;
    ids.remove(from);
    let to = match before {
        Some(anchor) => ids.iter().position(|&item| item == anchor).ok_or(MISSING)?,
        None => ids.len(),
    };
    if from == to {
        return Ok(());
    }
    ids.insert(to, id);
    let first = from.min(to);
    let last = from.max(to);
    let engine = tx.engine();
    if engine == Engine::Sqlite {
        // SQLite checks uniqueness per row, so vacate the affected positive
        // slots before assigning them. No other writer can claim those slots
        // before this transaction commits or rolls back.
        let stage = Query::update()
            .table(DESIGNS)
            .value("position", Expr::val(0).sub(Expr::col("position")))
            .and_where(Expr::col("profile_id").eq(owner))
            .and_where(Expr::col("status").eq("active"))
            .and_where(Expr::col("position").between(positions[first], positions[last]))
            .take();
        query_tx!(tx, stage, query_with, execute)?;
    }
    let slots = expressions::ordered_slots(engine, &ids[first..=last], &positions[first..=last])?;
    let next = CommonTableExpression::new()
        .table_name("next")
        .columns(["id", "pos"])
        .query(slots)
        .to_owned();
    let update = Query::update()
        .with_cte(WithClause::new().cte(next).to_owned())
        .table(DESIGNS)
        .from("next")
        .value("position", Expr::col(("next", "pos")))
        .and_where(Expr::col((DESIGNS, "profile_id")).eq(owner))
        .and_where(Expr::col((DESIGNS, "id")).equals(("next", "id")))
        .and_where(Expr::col((DESIGNS, "position")).ne(Expr::col(("next", "pos"))))
        .take();
    query_tx!(tx, update, query_with, execute)?;
    Ok(())
}
