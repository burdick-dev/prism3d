//! Persist the public client registration for each callback URI.

use sea_query::{Expr, ExprTrait, OnConflict, PostgresQueryBuilder, Query};
use sea_query_sqlx::SqlxBinder;
use sqlx::{AssertSqlSafe, PgPool};

const CLIENTS: &str = "prusa_clients";

pub(in crate::prusa) async fn find(
    pool: &PgPool,
    redirect_uri: &str,
) -> sqlx::Result<Option<String>> {
    let (sql, args) = Query::select()
        .column("client_id")
        .from(CLIENTS)
        .and_where(Expr::col("redirect_uri").eq(redirect_uri))
        .build_sqlx(PostgresQueryBuilder);
    sqlx::query_scalar_with(AssertSqlSafe(sql), args)
        .fetch_optional(pool)
        .await
}

pub(in crate::prusa) async fn save(
    pool: &PgPool,
    redirect_uri: &str,
    client_id: &str,
) -> sqlx::Result<String> {
    // Return the existing winner when another service registered concurrently.
    let (sql, args) = Query::insert()
        .into_table(CLIENTS)
        .columns(["redirect_uri", "client_id"])
        .values_panic([redirect_uri.into(), client_id.into()])
        .on_conflict(
            OnConflict::column("redirect_uri")
                .value("client_id", Expr::col((CLIENTS, "client_id")))
                .to_owned(),
        )
        .returning_col("client_id")
        .build_sqlx(PostgresQueryBuilder);
    sqlx::query_scalar_with(AssertSqlSafe(sql), args)
        .fetch_one(pool)
        .await
}

#[cfg(test)]
mod tests {
    #[tokio::test]
    async fn a_registration_conflict_returns_the_client_already_saved_for_that_callback() {
        let db = test_support::machines_database().await;
        let callback = "https://workshop.example.test/prusa/callback";
        let first = super::save(&db.pool, callback, "first-client")
            .await
            .unwrap();
        let next = super::save(&db.pool, callback, "second-client")
            .await
            .unwrap();
        let persisted = super::find(&db.pool, callback).await.unwrap();
        assert_eq!(first, "first-client");
        assert_eq!(next, "first-client");
        assert_eq!(persisted.as_deref(), Some("first-client"));
    }
}
