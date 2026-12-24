use sea_query::{Expr, Func, Order, PostgresQueryBuilder, Query};
use sea_query_sqlx::SqlxBinder;
use sqlx::{AssertSqlSafe, PgConnection, PgPool};
use uuid::Uuid;

use super::{Proxy, TAILSCALE_SERVE, TAILSCALE_SERVE_NAME};
use crate::network::store::{List, SHOWN};

const TABLE: &str = List::TrustedProxies.table();

pub(super) async fn list(pool: &PgPool) -> sqlx::Result<Vec<Proxy>> {
    let (sql, args) = Query::select()
        .columns(["id", "name", "created_at", "last_forwarded_at"])
        .expr_as(Expr::cust(SHOWN), "network")
        .from(TABLE)
        .order_by_columns(["created_at", "network", "id"].map(|column| (column, Order::Asc)))
        .build_sqlx(PostgresQueryBuilder);
    sqlx::query_as_with(AssertSqlSafe(sql), args)
        .fetch_all(pool)
        .await
}

/// Keep the prefix even for one address; the proxy walk requires CIDR text.
pub(crate) async fn networks(pool: &PgPool) -> sqlx::Result<Vec<(Uuid, String)>> {
    let (sql, args) = Query::select()
        .column("id")
        .expr(Func::cast_as(Expr::col("network"), "text"))
        .from(TABLE)
        .build_sqlx(PostgresQueryBuilder);
    sqlx::query_as_with(AssertSqlSafe(sql), args)
        .fetch_all(pool)
        .await
}

pub(crate) async fn note_forwarded(pool: &PgPool, ids: Vec<Uuid>) -> sqlx::Result<()> {
    let (sql, args) = Query::update()
        .table(TABLE)
        .value("last_forwarded_at", Expr::current_timestamp())
        .and_where(Expr::cust_with_exprs(
            "$1 = ANY($2)",
            [Expr::col("id"), Expr::val(ids)],
        ))
        .build_sqlx(PostgresQueryBuilder);
    sqlx::query_with(AssertSqlSafe(sql), args)
        .execute(pool)
        .await?;
    Ok(())
}

/// Insert in input order using `WITH ORDINALITY`. Skip existing proxies using the CIDR exclusion
/// constraint, but leave both out if the cross-list trigger refuses either address.
pub(super) async fn trust_serve(tx: &mut PgConnection) -> sqlx::Result<Vec<Proxy>> {
    let sql = format!(
        "insert into trusted_proxies (id, network, name) \
         select gen_random_uuid(), network(address::inet), $2 \
         from unnest($1::text[]) with ordinality as serve(address, place) order by place \
         on conflict do nothing \
         returning id, {SHOWN} as network, name, created_at, last_forwarded_at"
    );
    // ast-grep-ignore: owner-handwritten-query
    sqlx::query_as(AssertSqlSafe(sql))
        .bind(TAILSCALE_SERVE)
        .bind(TAILSCALE_SERVE_NAME)
        .fetch_all(tx)
        .await
}
