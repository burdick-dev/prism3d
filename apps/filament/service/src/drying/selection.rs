//! Resolve the dryer and spool codes a person picked when recording a run.

use std::collections::HashMap;

use sea_query::{
    CaseStatement, Expr, ExprTrait, LockType, Order, PostgresQueryBuilder, Query,
    extension::postgres::PgFunc,
};
use sea_query_sqlx::SqlxBinder;
use sqlx::{AssertSqlSafe, PgConnection};
use uuid::Uuid;

use crate::Failure;
use crate::details::Stored;
use crate::details::stored;
use crate::spool_name::spool_name;

/// The id of the dryer with `code`, refusing a place that is not a dryer. A run somewhere else
/// names no place.
pub(super) async fn dryer(change: &mut PgConnection, code: &str) -> Result<Uuid, Failure> {
    let (sql, args) = Query::select()
        .columns(["id", "kind"])
        .from("places")
        .and_where(Expr::col("code").eq(crate::places::normal(code)))
        .build_sqlx(PostgresQueryBuilder);
    let found: Option<(Uuid, String)> = sqlx::query_as_with(AssertSqlSafe(sql), args)
        .fetch_optional(change)
        .await?;
    match found {
        None => Err(crate::places::no_place()),
        Some((id, kind)) if kind == "dryer" => Ok(id),
        Some(_) => Err(Failure::Refused(
            "Pick a dryer, or Somewhere else.".to_string(),
        )),
    }
}

/// Why the spool `code` can't be dried: a conflict while it is on order, as every change that
/// needs it in hand is, and a refusal once it is used up.
fn not_dried(code: &str, unready: &str, stored: &Stored) -> Failure {
    let text = format!(
        "Spool {} {unready}, so it can't be dried.",
        spool_name(code, stored)
    );
    if unready == "is on order" {
        return Failure::Conflict(text);
    }
    Failure::Refused(text)
}

/// The ids of the spools with `codes`, each one neither used up nor on order.
/// Hold them in id order until the transaction records their participation.
pub(crate) async fn in_use(
    change: &mut PgConnection,
    codes: &[&str],
) -> Result<Vec<Uuid>, Failure> {
    let (sql, args) = Query::select()
        .columns([("s", "code"), ("s", "id")])
        .expr(
            CaseStatement::new()
                .case(Expr::col(("s", "on_order")), "is on order")
                .case(Expr::col(("s", "archived_at")).is_not_null(), "is used up"),
        )
        .expr(Expr::cust(stored!()))
        .from_as("spools", "s")
        .and_where(Expr::col(("s", "code")).eq(PgFunc::any(
            codes.iter().map(ToString::to_string).collect::<Vec<_>>(),
        )))
        .order_by(("s", "id"), Order::Asc)
        .lock_with_tables(LockType::Share, ["s"])
        .build_sqlx(PostgresQueryBuilder);
    let found: Vec<(String, Uuid, Option<String>, sqlx::types::Json<Stored>)> =
        sqlx::query_as_with(AssertSqlSafe(sql), args)
            .fetch_all(change)
            .await?;
    let by_code: HashMap<String, (Uuid, Option<String>, sqlx::types::Json<Stored>)> = found
        .into_iter()
        .map(|(code, id, unready, stored)| (code, (id, unready, stored)))
        .collect();
    codes
        .iter()
        .map(|code| match by_code.get(*code) {
            None => Err(Failure::NotFound(format!("No spool has the code {code}."))),
            Some((_, Some(unready), stored)) => Err(not_dried(code, unready, &stored.0)),
            Some((id, None, _)) => Ok(*id),
        })
        .collect()
}
