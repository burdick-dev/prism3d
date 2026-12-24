//! Persist the public client registration for each callback URI.

use printer_service::{database::Pool, query_pool};
use sea_query::{Expr, ExprTrait, OnConflict, Query};

const CLIENTS: &str = "prusa_clients";

pub(in crate::prusa) async fn find(
    pool: &Pool,
    redirect_uri: &str,
) -> sqlx::Result<Option<String>> {
    let statement = Query::select()
        .column("client_id")
        .from(CLIENTS)
        .and_where(Expr::col("redirect_uri").eq(redirect_uri))
        .take();
    query_pool!(pool, statement, query_scalar_with, fetch_optional)
}

pub(in crate::prusa) async fn save(
    pool: &Pool,
    redirect_uri: &str,
    client_id: &str,
) -> sqlx::Result<String> {
    // Return the existing winner when another service registered concurrently.
    let statement = Query::insert()
        .into_table(CLIENTS)
        .columns(["redirect_uri", "client_id"])
        .values_panic([redirect_uri.into(), client_id.into()])
        .on_conflict(
            OnConflict::column("redirect_uri")
                .value("client_id", Expr::col((CLIENTS, "client_id")))
                .to_owned(),
        )
        .returning_col("client_id")
        .take();
    query_pool!(pool, statement, query_scalar_with, fetch_one)
}

#[cfg(test)]
mod tests {
    #[tokio::test]
    async fn a_registration_conflict_returns_the_client_already_saved_for_that_callback() {
        let db = test_support::machines_database().await;
        let pool = super::Pool::Postgres(db.pool.clone());
        let callback = "https://workshop.example.test/prusa/callback";
        let first = super::save(&pool, callback, "first-client").await.unwrap();
        let next = super::save(&pool, callback, "second-client").await.unwrap();
        let persisted = super::find(&pool, callback).await.unwrap();
        assert_eq!(first, "first-client");
        assert_eq!(next, "first-client");
        assert_eq!(persisted.as_deref(), Some("first-client"));
    }
}
