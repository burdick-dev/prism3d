use std::net::IpAddr;

use sea_query::{
    Expr, ExprTrait, Func, InsertStatement, JoinType, Order, PostgresQueryBuilder, Query,
};
use sea_query_sqlx::SqlxBinder;
use sqlx::{AssertSqlSafe, PgConnection, types::Json};
use uuid::Uuid;

use super::Address;
use crate::database::{Engine, Pool, Transaction, now, query_pool, query_tx};
use crate::network::store::sqlite::{Cidr, ENTRY_COLUMNS};
use crate::network::store::{List, canonical_cidr, covers_address, host_addresses, shown};

const TABLE: &str = List::SpoolmanAddresses.table();
const DEVICES: &str = "tailnet_devices";

mod followed;

pub(crate) use followed::refresh_followed;

pub(super) async fn list(pool: &Pool) -> sqlx::Result<Vec<Address>> {
    let statement = Query::select()
        .columns(
            [
                "id",
                "name",
                "created_at",
                "last_request_at",
                "tailnet_device",
            ]
            .map(|c| (TABLE, c)),
        )
        .expr_as(shown(pool.engine()), "network")
        .expr_as(Expr::col((DEVICES, "gone_since")), "device_gone_since")
        .from(TABLE)
        .join(
            JoinType::LeftJoin,
            DEVICES,
            Expr::col((DEVICES, "id")).equals((TABLE, "tailnet_device")),
        )
        .order_by((TABLE, "created_at"), Order::Asc)
        .order_by("network", Order::Asc)
        .order_by((TABLE, "id"), Order::Asc)
        .take();
    query_pool!(pool, statement, query_as_with, fetch_all)
}

pub(super) async fn device(
    tx: &mut Transaction<'_>,
    id: &str,
) -> sqlx::Result<Option<(String, Vec<String>, bool)>> {
    let listed = Query::select()
        .column("id")
        .from(TABLE)
        .and_where(Expr::col("tailnet_device").equals((DEVICES, "id")))
        .take();
    let statement = Query::select()
        .column("name")
        .expr(host_addresses(
            tx.engine(),
            Expr::col((DEVICES, "addresses")),
        ))
        .expr(Expr::exists(listed))
        .from(DEVICES)
        .and_where(Expr::col("id").eq(id))
        .and_where(Expr::col("gone_since").is_null())
        .take();
    let row: Option<(String, Json<Vec<String>>, bool)> =
        query_tx!(tx, statement, query_as_with, fetch_optional)?;
    Ok(row.map(|(name, Json(addresses), listed)| (name, addresses, listed)))
}

/// Use the caller's transaction for the entire batch, so an overlapping address refuses it.
pub(super) async fn insert_device_addresses(
    tx: &mut Transaction<'_>,
    name: &str,
    device: &str,
    addresses: &[String],
) -> sqlx::Result<Vec<Address>> {
    match tx {
        Transaction::Postgres(tx) => insert_postgres_device(tx, name, device, addresses).await,
        Transaction::Sqlite(..) => insert_sqlite_device(tx, name, device, addresses).await,
    }
}

async fn insert_postgres_device(
    tx: &mut PgConnection,
    name: &str,
    device: &str,
    addresses: &[String],
) -> sqlx::Result<Vec<Address>> {
    let entries = Query::select()
        .expr(Func::cust("gen_random_uuid"))
        .expr(canonical_cidr(Expr::col("a")))
        .expr(Expr::val(name))
        .expr(Expr::val(device))
        .from_function(
            Func::cust("unnest").arg(Func::cast_as(addresses.to_vec(), "text[]")),
            "a",
        )
        .take();
    let (sql, args) = Query::insert()
        .into_table(TABLE)
        .columns(["id", "network", "name", "tailnet_device"])
        .select_from(entries)
        .expect("the address query selects each insert column")
        .returning(List::SpoolmanAddresses.returning(Engine::Postgres))
        .build_sqlx(PostgresQueryBuilder);
    sqlx::query_as_with(AssertSqlSafe(sql), args)
        .fetch_all(tx)
        .await
}

async fn insert_sqlite_device(
    tx: &mut Transaction<'_>,
    name: &str,
    device: &str,
    addresses: &[String],
) -> sqlx::Result<Vec<Address>> {
    if addresses.is_empty() {
        return Ok(Vec::new());
    }
    let statement = Query::select().expr(now(Engine::Sqlite)).take();
    let at: String = query_tx!(tx, statement, query_scalar_with, fetch_one)?;
    let mut added = Vec::with_capacity(addresses.len());
    for address in addresses {
        let mut statement = sqlite_device_entry(&Cidr::from_input(address)?, name, device, &at);
        statement.returning(List::SpoolmanAddresses.returning(Engine::Sqlite));
        added.push(query_tx!(tx, statement, query_as_with, fetch_one)?);
    }
    Ok(added)
}

fn sqlite_device_entry(
    network: &Cidr,
    name: &str,
    device: &str,
    created_at: &str,
) -> InsertStatement {
    Query::insert()
        .into_table(TABLE)
        .columns(
            ENTRY_COLUMNS
                .into_iter()
                .chain(["tailnet_device", "created_at"]),
        )
        .values(
            network
                .entry(Uuid::new_v4(), name)
                .into_iter()
                .chain([Expr::val(device), Expr::val(created_at)]),
        )
        .expect("each device address column has one value")
        .take()
}

fn admits_address(engine: Engine, caller: IpAddr) -> Expr {
    match engine {
        Engine::Postgres => covers_address(&caller.to_string()),
        Engine::Sqlite => Cidr::host(caller).overlaps(),
    }
}

/// The entry that admits `caller`, if one does, noting when it last made a request. Entries never
/// overlap, so at most one does.
pub async fn admits(pool: &Pool, caller: IpAddr) -> sqlx::Result<Option<Uuid>> {
    let engine = pool.engine();
    let statement = Query::update()
        .table(TABLE)
        .value("last_request_at", now(engine))
        .and_where(admits_address(engine, caller))
        .returning_col("id")
        .take();
    query_pool!(pool, statement, query_scalar_with, fetch_optional)
}

/// Whether an entry still covers `caller`, without noting a request: an open websocket asks this,
/// and holding one open is not making requests.
pub async fn covers(pool: &Pool, caller: IpAddr) -> sqlx::Result<bool> {
    let entry = Query::select()
        .column("id")
        .from(TABLE)
        .and_where(admits_address(pool.engine(), caller))
        .take();
    let statement = Query::select().expr(Expr::exists(entry)).take();
    query_pool!(pool, statement, query_scalar_with, fetch_one)
}
