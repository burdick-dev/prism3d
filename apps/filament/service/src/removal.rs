//! Removing a used-up spool, and restoring it (#123 step 6, ADR 0021). A removed spool leaves My
//! spools, Used up, search and every spool picker; its prints and its page stay, and its page
//! offers to restore it. Restoring brings it back as used up.

use axum::extract::Path;
use axum::extract::State;
use axum::http::Method;
use axum::response::Response;
use filament::spool_code::SpoolCode;
use sea_query::{Expr, ExprTrait, Func, PostgresQueryBuilder, Query};
use sea_query_sqlx::SqlxBinder;
use serde_json::json;
use sqlx::AssertSqlSafe;
use uuid::Uuid;

use crate::AppState;
use crate::Failure;
use crate::finishing::answer;
use crate::history::Change;
use crate::history::current;
use crate::history::record;

/// `POST` removes the used-up spool `code`; `DELETE` restores it, as used up.
pub async fn removed(
    method: Method,
    State(state): State<AppState>,
    Path(code): Path<SpoolCode>,
) -> Result<Response, Failure> {
    mark(&state, &code, method == Method::POST).await?;
    answer(&state, &code).await
}

/// Removes the used-up spool `code`, or restores it as used up, for the app and the public API
/// alike.
pub async fn mark(state: &AppState, code: &str, removed: bool) -> Result<(), Failure> {
    let mut change = state.pool.begin().await?;
    let spool = current(&mut change, code).await?;
    let refusal = match (removed, spool.archived, spool.removed) {
        (true, false, _) => Some("Only a used-up spool can be removed. Mark it used up first."),
        (true, _, true) => Some("This spool is removed already."),
        (false, _, false) => Some("This spool is not removed."),
        _ => None,
    };
    if let Some(refusal) = refusal {
        return Err(Failure::Conflict(refusal.to_string()));
    }
    set_removed(&mut change, spool.id, removed).await?;
    let kind = if removed { "removed" } else { "unremoved" };
    record(&mut change, spool.id, kind, json!({})).await?;
    change.commit().await?;
    Ok(())
}

async fn set_removed(change: &mut Change<'_>, spool: Uuid, removed: bool) -> sqlx::Result<()> {
    let (sql, args) = Query::update()
        .table("spools")
        .value(
            "removed_at",
            Expr::case(Expr::val(removed), Func::cust("now")),
        )
        .and_where(Expr::col("id").eq(spool))
        .build_sqlx(PostgresQueryBuilder);
    sqlx::query_with(AssertSqlSafe(sql), args)
        .execute(&mut **change)
        .await?;
    Ok(())
}
