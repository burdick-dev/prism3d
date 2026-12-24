use sea_query::{
    Asterisk, CommonTableExpression, Expr, ExprTrait, Func, Order, PostgresQueryBuilder, Query,
    WithClause,
};
use sea_query_sqlx::SqlxBinder;
use sqlx::{AssertSqlSafe, PgTransaction};
use uuid::Uuid;

use super::{ApiError, DESIGNS, MISSING};

pub(super) async fn move_before(
    tx: &mut PgTransaction<'_>,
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
    let (sql, args) = Query::select()
        .columns(["id", "position"])
        .from(DESIGNS)
        .and_where(Expr::col("profile_id").eq(owner))
        .and_where(Expr::col("status").eq("active"))
        .order_by("position", Order::Asc)
        .build_sqlx(PostgresQueryBuilder);
    let rows: Vec<(Uuid, i64)> = sqlx::query_as_with(AssertSqlSafe(sql), args)
        .fetch_all(&mut **tx)
        .await?;
    let (mut ids, positions): (Vec<_>, Vec<_>) = rows.into_iter().unzip();
    let from = ids.iter().position(|&item| item == id).ok_or(MISSING)?;
    ids.remove(from);
    let to = match before {
        Some(anchor) => ids.iter().position(|&item| item == anchor).ok_or(MISSING)?,
        None => ids.len(),
    };
    ids.insert(to, id);
    // Unnest the arrays together so each design gets its matching slot in one update.
    let slots = Query::select()
        .column(Asterisk)
        .from_function(Func::cust("unnest").arg(ids).arg(positions), "slots")
        .take();
    let next = CommonTableExpression::new()
        .table_name("next")
        .columns(["id", "pos"])
        .query(slots)
        .to_owned();
    let (sql, args) = Query::update()
        .with_cte(WithClause::new().cte(next).to_owned())
        .table(DESIGNS)
        .from("next")
        .value("position", Expr::col(("next", "pos")))
        .and_where(Expr::col((DESIGNS, "profile_id")).eq(owner))
        .and_where(Expr::col((DESIGNS, "id")).equals(("next", "id")))
        .and_where(Expr::col((DESIGNS, "position")).ne(Expr::col(("next", "pos"))))
        .build_sqlx(PostgresQueryBuilder);
    sqlx::query_with(AssertSqlSafe(sql), args)
        .execute(&mut **tx)
        .await?;
    Ok(())
}
