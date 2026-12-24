//! The SQL shared by the two network lists, including PostgreSQL's CIDR expressions.

use sea_query::{BinOper, Expr, ExprTrait, Func, PostgresQueryBuilder, Query};
use sea_query_sqlx::SqlxBinder;
use sqlx::{AssertSqlSafe, PgConnection, PgPool, postgres::PgRow};
use uuid::Uuid;

use super::Overlap;

/// An entry as Settings shows it: one address bare, a range with its prefix.
pub(crate) const SHOWN: &str = "case when masklen(network) = case family(network) when 4 then 32 \
                               else 128 end then host(network) else network::text end";

/// A network list that can be blocked by its own or the other list's exclusion constraint.
#[derive(Clone, Copy)]
pub(crate) enum List {
    TrustedProxies,
    SpoolmanAddresses,
}

impl List {
    pub(crate) const fn table(self) -> &'static str {
        match self {
            Self::TrustedProxies => "trusted_proxies",
            Self::SpoolmanAddresses => "spoolman_addresses",
        }
    }

    const fn last_seen(self) -> &'static str {
        match self {
            Self::TrustedProxies => "last_forwarded_at",
            Self::SpoolmanAddresses => "last_request_at",
        }
    }
}

/// PostgreSQL clears host bits when converting an input address or range to CIDR.
pub(crate) fn canonical_cidr(address: Expr) -> Expr {
    Func::cust("network")
        .arg(Func::cast_as(address, "inet"))
        .into()
}

/// PostgreSQL's inclusive network containment operator.
pub(crate) fn covers_address(address: &str) -> Expr {
    Expr::col("network").binary(BinOper::Custom(">>="), Func::cast_as(address, "inet"))
}

/// PostgreSQL's host rendering drops each `inet` mask and keeps the array's order.
pub(crate) fn host_addresses(addresses: Expr) -> Expr {
    Expr::cust_with_expr("ARRAY(SELECT host(a) FROM unnest($1) a)", addresses)
}

pub(super) async fn insert<T>(
    tx: &mut PgConnection,
    list: List,
    network: &str,
    name: &str,
) -> sqlx::Result<T>
where
    T: for<'r> sqlx::FromRow<'r, PgRow> + Send + Unpin,
{
    let (sql, args) = Query::insert()
        .into_table(list.table())
        .columns(["id", "network", "name"])
        .values([
            Expr::val(Uuid::new_v4()),
            canonical_cidr(Expr::val(network)),
            Expr::val(name),
        ])
        .expect("each network-entry column has one value")
        .returning(Query::returning().exprs([
            Expr::col("id"),
            Expr::cust_with_expr("$1 AS network", Expr::cust(SHOWN)),
            Expr::col("name"),
            Expr::col("created_at"),
            Expr::col(list.last_seen()),
        ]))
        .build_sqlx(PostgresQueryBuilder);
    sqlx::query_as_with(AssertSqlSafe(sql), args)
        .fetch_one(tx)
        .await
}

pub(crate) async fn remove(tx: &mut PgConnection, list: List, id: Uuid) -> sqlx::Result<u64> {
    let (sql, args) = Query::delete()
        .from_table(list.table())
        .and_where(Expr::col("id").eq(id))
        .build_sqlx(PostgresQueryBuilder);
    Ok(sqlx::query_with(AssertSqlSafe(sql), args)
        .execute(tx)
        .await?
        .rows_affected())
}

/// Find the first overlapping input by PostgreSQL `WITH ORDINALITY`, then the oldest matching
/// entry; the overlap and containment predicates must compare normalized CIDRs.
pub(crate) async fn overlap(
    pool: &PgPool,
    list: List,
    networks: &[&str],
) -> sqlx::Result<Option<Overlap>> {
    let table = list.table();
    // Only identifiers selected by `List` and the fixed CIDR display expression are interpolated.
    let sql = format!(
        "select name, {SHOWN} as shown, network >>= network(ours.address::inet) as covers, \
         (select {SHOWN} from (select network(ours.address::inet) as network) shown) as ours \
         from {table}, unnest($1::text[]) with ordinality as ours(address, place) \
         where network && network(ours.address::inet) order by ours.place, created_at limit 1"
    );
    // ast-grep-ignore: owner-handwritten-query
    sqlx::query_as(AssertSqlSafe(sql))
        .bind(networks)
        .fetch_optional(pool)
        .await
}
