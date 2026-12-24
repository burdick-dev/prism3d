//! The SQL shared by the two network lists, including PostgreSQL's CIDR expressions.

use sea_query::{BinOper, Expr, ExprTrait, Func, Query, ReturningClause};
use sqlx::AssertSqlSafe;
use uuid::Uuid;

use super::Overlap;
use crate::database::{Engine, Pool, Transaction, query_tx};

pub(crate) mod sqlite;

pub(crate) const POSTGRES_SHOWN: &str = "case when masklen(network) = case family(network) when 4 then 32 \
     else 128 end then host(network) else network::text end";

/// An entry as Settings shows it: one address bare, a range with its prefix.
pub(crate) fn shown(engine: Engine) -> Expr {
    Expr::cust(match engine {
        Engine::Postgres => POSTGRES_SHOWN,
        Engine::Sqlite => sqlite::SHOWN,
    })
}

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

    /// The common shape of a stored entry returned to Settings.
    pub(crate) fn returning(self, engine: Engine) -> ReturningClause {
        let alias = match engine {
            Engine::Postgres => "$1 AS network",
            Engine::Sqlite => "? AS network",
        };
        let mut fields = vec![
            Expr::col("id"),
            Expr::cust_with_expr(alias, shown(engine)),
            Expr::col("name"),
            Expr::col("created_at"),
            Expr::col(self.last_seen()),
        ];
        if matches!(self, Self::SpoolmanAddresses) {
            fields.push(Expr::col("tailnet_device"));
        }
        Query::returning().exprs(fields)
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

/// Project ordered bare device addresses as JSON on either engine.
pub(crate) fn host_addresses(engine: Engine, addresses: Expr) -> Expr {
    match engine {
        Engine::Postgres => {
            // Drop each inet mask in the array's original order.
            Expr::cust_with_expr(
                "array_to_json(ARRAY(SELECT host(a) FROM unnest($1) a))",
                addresses,
            )
        }
        Engine::Sqlite => addresses,
    }
}

pub(super) async fn insert<T>(
    tx: &mut Transaction<'_>,
    list: List,
    network: &str,
    name: &str,
) -> sqlx::Result<T>
where
    T: for<'r> sqlx::FromRow<'r, sqlx::postgres::PgRow>
        + for<'r> sqlx::FromRow<'r, sqlx::sqlite::SqliteRow>
        + Send
        + Unpin,
{
    let engine = tx.engine();
    let mut statement = Query::insert();
    statement.into_table(list.table());
    match engine {
        Engine::Postgres => statement.columns(["id", "network", "name"]).values([
            Expr::val(Uuid::new_v4()),
            canonical_cidr(Expr::val(network)),
            Expr::val(name),
        ]),
        Engine::Sqlite => statement
            .columns(sqlite::ENTRY_COLUMNS)
            .values(sqlite::Cidr::from_input(network)?.entry(Uuid::new_v4(), name)),
    }
    .expect("each network-entry column has one value");
    statement.returning(list.returning(engine));
    query_tx!(tx, statement, query_as_with, fetch_one)
}

pub(crate) async fn remove(tx: &mut Transaction<'_>, list: List, id: Uuid) -> sqlx::Result<u64> {
    let statement = Query::delete()
        .from_table(list.table())
        .and_where(Expr::col("id").eq(id))
        .take();
    Ok(query_tx!(tx, statement, query_with, execute)?.rows_affected())
}

/// Find the first overlapping input, then the oldest matching entry.
pub(crate) async fn overlap(
    pool: &Pool,
    list: List,
    networks: &[&str],
) -> sqlx::Result<Option<Overlap>> {
    match pool {
        Pool::Postgres(pool) => postgres_overlap(pool, list, networks).await,
        Pool::Sqlite(pool) => sqlite::overlap(pool, list, networks).await,
    }
}

/// PostgreSQL normalizes the inputs and matches them in `WITH ORDINALITY` order.
async fn postgres_overlap(
    pool: &sqlx::PgPool,
    list: List,
    networks: &[&str],
) -> sqlx::Result<Option<Overlap>> {
    let table = list.table();
    // Only identifiers selected by `List` and the fixed CIDR display expression are interpolated.
    let sql = format!(
        "select name, {POSTGRES_SHOWN} as shown, network >>= network(ours.address::inet) as covers, \
         (select {POSTGRES_SHOWN} from (select network(ours.address::inet) as network) shown) as ours \
         from {table}, unnest($1::text[]) with ordinality as ours(address, place) \
         where network && network(ours.address::inet) order by ours.place, created_at limit 1"
    );
    // ast-grep-ignore: owner-handwritten-query
    sqlx::query_as(AssertSqlSafe(sql))
        .bind(networks)
        .fetch_optional(pool)
        .await
}
