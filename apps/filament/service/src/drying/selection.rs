//! Resolve the dryer and spool codes a person picked when recording a run.

use std::collections::HashMap;

use sea_query::{
    CaseStatement, Expr, ExprTrait, Func, LockType, Order, Query, SelectStatement,
    extension::postgres::PgFunc,
};
use uuid::Uuid;

use crate::Failure;
use crate::database::expressions::stored_spool;
use crate::database::{Engine, Transaction, query_tx};
use crate::details::Stored;
use crate::spool_name::spool_name;

pub(crate) fn code_matches(engine: Engine, column: Expr, codes: &[&str]) -> Expr {
    match engine {
        Engine::Postgres => column.eq(PgFunc::any(
            codes.iter().map(ToString::to_string).collect::<Vec<_>>(),
        )),
        Engine::Sqlite => column.in_subquery(
            Query::select()
                .column("value")
                .from_function(
                    Func::cust("json_each").arg(serde_json::json!(codes)),
                    "codes",
                )
                .take(),
        ),
    }
}

/// SQLite has no arrays. Expand one JSON parameter and recover the UUID BLOBs
/// before comparing to a spool id, even for large selections.
pub(crate) fn sqlite_spools(spools: &[Uuid]) -> SelectStatement {
    Query::select()
        .expr_as(Expr::cust("unhex(value, '-')"), "spool_id")
        .from_function(
            Func::cust("json_each").arg(serde_json::json!(spools)),
            "spool_ids",
        )
        .take()
}

/// The id of the dryer with `code`, refusing a place that is not a dryer. A run somewhere else
/// names no place.
pub(super) async fn dryer(change: &mut Transaction<'_>, code: &str) -> Result<Uuid, Failure> {
    let found: Option<(Uuid, String)> = query_tx!(
        change,
        Query::select()
            .columns(["id", "kind"])
            .from("places")
            .and_where(Expr::col("code").eq(crate::places::normal(code))),
        query_as_with,
        fetch_optional
    )?;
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
    change: &mut Transaction<'_>,
    codes: &[&str],
) -> Result<Vec<Uuid>, Failure> {
    let engine = change.engine();
    let found: Vec<(String, Uuid, Option<String>, sqlx::types::Json<Stored>)> = query_tx!(
        change,
        Query::select()
            .columns([("s", "code"), ("s", "id")])
            .expr(
                CaseStatement::new()
                    .case(Expr::col(("s", "on_order")), "is on order")
                    .case(Expr::col(("s", "archived_at")).is_not_null(), "is used up"),
            )
            .expr(stored_spool(engine))
            .from_as("spools", "s")
            .and_where(code_matches(engine, Expr::col(("s", "code")), codes))
            .order_by(("s", "id"), Order::Asc)
            .lock_with_tables(LockType::Share, ["s"]),
        query_as_with,
        fetch_all
    )?;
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
