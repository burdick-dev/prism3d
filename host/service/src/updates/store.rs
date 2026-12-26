//! The Host keeps only the latest release check, and only while opted in.

use prism3d_host_db::{Transaction, query_tx};
use sea_query::{Expr, ExprTrait, OnConflict, Query};
use uuid::Uuid;

const TABLE: &str = "release_updates";
const COLUMNS: [&str; 2] = ["revision", "result"];

#[derive(sqlx::FromRow)]
pub(super) struct Saved {
    pub revision: Uuid,
    pub result: Option<String>,
}

pub(super) async fn read(tx: &mut Transaction<'_>) -> sqlx::Result<Option<Saved>> {
    let statement = Query::select().columns(COLUMNS).from(TABLE).take();
    query_tx!(tx, statement, query_as_with, fetch_optional)
}

pub(super) async fn enable(tx: &mut Transaction<'_>) -> sqlx::Result<Saved> {
    // Updating only the constant key returns the existing state without a
    // gap in which a concurrent opt-out could delete it before a second read.
    let statement = Query::insert()
        .into_table(TABLE)
        .columns(["revision"])
        .values([Expr::val(Uuid::new_v4())])
        .expect("a new opt-in supplies just the revision")
        .on_conflict(
            OnConflict::column("singleton")
                .update_column("singleton")
                .to_owned(),
        )
        .returning(Query::returning().columns(COLUMNS))
        .take();
    query_tx!(tx, statement, query_as_with, fetch_one)
}

pub(super) async fn disable(tx: &mut Transaction<'_>) -> sqlx::Result<()> {
    let statement = Query::delete().from_table(TABLE).take();
    query_tx!(tx, statement, query_with, execute)?;
    Ok(())
}

/// Consume the revision observed before the network request. A competing
/// save or a change of consent invalidates that revision.
pub(super) async fn save(
    tx: &mut Transaction<'_>,
    revision: Uuid,
    result: &str,
) -> sqlx::Result<bool> {
    let statement = Query::update()
        .table(TABLE)
        .value("revision", Uuid::new_v4())
        .value("result", result)
        .and_where(Expr::col("revision").eq(revision))
        .take();
    Ok(query_tx!(tx, statement, query_with, execute)?.rows_affected() == 1)
}

#[cfg(test)]
mod tests;
