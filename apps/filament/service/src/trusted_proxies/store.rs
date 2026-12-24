use sea_query::{Expr, ExprTrait, Func, Order, Query, UnionType};
use sea_query_sqlx::SqlxBinder;
use sqlx::{AssertSqlSafe, PgConnection, SqlitePool};
use uuid::Uuid;

use super::{Proxy, TAILSCALE_SERVE, TAILSCALE_SERVE_NAME};
use crate::database::{Engine, Pool, Transaction, now, query_pool, query_tx};
use crate::network::store::sqlite::{Cidr, ENTRY_COLUMNS};
use crate::network::store::{List, POSTGRES_SHOWN, shown};

const TABLE: &str = List::TrustedProxies.table();

pub(super) async fn list(pool: &Pool) -> sqlx::Result<Vec<Proxy>> {
    let statement = Query::select()
        .columns(["id", "name", "created_at", "last_forwarded_at"])
        .expr_as(shown(pool.engine()), "network")
        .from(TABLE)
        .order_by_columns(["created_at", "network", "id"].map(|column| (column, Order::Asc)))
        .take();
    query_pool!(pool, statement, query_as_with, fetch_all)
}

/// Keep the prefix even for one address; the proxy walk requires CIDR text.
pub(crate) async fn networks(pool: &Pool) -> sqlx::Result<Vec<(Uuid, String)>> {
    if let Pool::Sqlite(pool) = pool {
        return sqlite_networks(pool).await;
    }
    let statement = Query::select()
        .column("id")
        .expr(Func::cast_as(Expr::col("network"), "text"))
        .from(TABLE)
        .take();
    query_pool!(pool, statement, query_as_with, fetch_all)
}

#[derive(sqlx::FromRow)]
struct StoredNetwork {
    id: Uuid,
    network: String,
    network_family: i32,
    network_first: Vec<u8>,
    network_last: Vec<u8>,
}

async fn sqlite_networks(pool: &SqlitePool) -> sqlx::Result<Vec<(Uuid, String)>> {
    let (sql, args) = Query::select()
        .columns([
            "id",
            "network",
            "network_family",
            "network_first",
            "network_last",
        ])
        .from(TABLE)
        .build_sqlx(sea_query::SqliteQueryBuilder);
    let rows: Vec<StoredNetwork> = sqlx::query_as_with(AssertSqlSafe(sql), args)
        .fetch_all(pool)
        .await?;
    rows.into_iter()
        .map(|row| {
            let network = Cidr::from_input(&row.network)?;
            if network.matches_bounds(row.network_family, &row.network_first, &row.network_last) {
                Ok((row.id, network.text()))
            } else {
                Err(sqlx::Error::Protocol(
                    "trusted proxy CIDR and bounds disagree".into(),
                ))
            }
        })
        .collect()
}

pub(crate) async fn note_forwarded(pool: &Pool, ids: Vec<Uuid>) -> sqlx::Result<()> {
    let engine = pool.engine();
    let statement = Query::update()
        .table(TABLE)
        .value("last_forwarded_at", now(engine))
        .and_where(match engine {
            Engine::Postgres => {
                Expr::cust_with_exprs("$1 = ANY($2)", [Expr::col("id"), Expr::val(ids)])
            }
            Engine::Sqlite => Expr::col("id").is_in(ids),
        })
        .take();
    query_pool!(pool, statement, query_with, execute)?;
    Ok(())
}

pub(super) async fn trust_serve(tx: &mut Transaction<'_>) -> sqlx::Result<Vec<Proxy>> {
    match tx {
        Transaction::Postgres(tx) => trust_postgres_serve(tx).await,
        Transaction::Sqlite(..) => trust_sqlite_serve(tx).await,
    }
}

/// Insert in input order using `WITH ORDINALITY`. Skip existing proxies using the CIDR exclusion
/// constraint, but leave both out if the cross-list trigger refuses either address.
async fn trust_postgres_serve(tx: &mut PgConnection) -> sqlx::Result<Vec<Proxy>> {
    let sql = format!(
        "insert into trusted_proxies (id, network, name) \
         select gen_random_uuid(), network(address::inet), $2 \
         from unnest($1::text[]) with ordinality as serve(address, place) order by place \
         on conflict do nothing \
         returning id, {POSTGRES_SHOWN} as network, name, created_at, last_forwarded_at"
    );
    // ast-grep-ignore: owner-handwritten-query
    sqlx::query_as(AssertSqlSafe(sql))
        .bind(TAILSCALE_SERVE)
        .bind(TAILSCALE_SERVE_NAME)
        .fetch_all(tx)
        .await
}

/// The write transaction holds SQLite's writer lock across the same-list check and insert.
/// The cross-list trigger aborts the whole statement if either candidate is refused.
async fn trust_sqlite_serve(tx: &mut Transaction<'_>) -> sqlx::Result<Vec<Proxy>> {
    let candidate = |address| {
        let network = Cidr::from_input(address)?;
        Ok::<_, sqlx::Error>(
            Query::select()
                .exprs(network.entry(Uuid::new_v4(), TAILSCALE_SERVE_NAME))
                .and_where(network.exists_in(List::TrustedProxies).not())
                .take(),
        )
    };
    let [ipv4, ipv6] = TAILSCALE_SERVE;
    let entries = candidate(ipv4)?
        .union(UnionType::All, candidate(ipv6)?)
        .take();
    let statement = Query::insert()
        .into_table(TABLE)
        .columns(ENTRY_COLUMNS)
        .select_from(entries)
        .expect("the serve query selects each insert column")
        .returning(List::TrustedProxies.returning(Engine::Sqlite))
        .take();
    query_tx!(tx, statement, query_as_with, fetch_all)
}
