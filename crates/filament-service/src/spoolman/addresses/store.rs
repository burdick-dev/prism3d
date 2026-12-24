use std::net::IpAddr;

use sea_query::{Expr, ExprTrait, Func, JoinType, Order, PostgresQueryBuilder, Query};
use sea_query_sqlx::SqlxBinder;
use sqlx::{AssertSqlSafe, PgConnection, PgPool};
use uuid::Uuid;

use super::Address;
use crate::network::store::{List, SHOWN, canonical_cidr, covers_address, host_addresses};

const TABLE: &str = List::SpoolmanAddresses.table();
const DEVICES: &str = "tailnet_devices";

pub(super) async fn list(pool: &PgPool) -> sqlx::Result<Vec<Address>> {
    let (sql, args) = Query::select()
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
        .expr_as(Expr::cust(SHOWN), "network")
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
        .build_sqlx(PostgresQueryBuilder);
    sqlx::query_as_with(AssertSqlSafe(sql), args)
        .fetch_all(pool)
        .await
}

pub(super) async fn device(
    tx: &mut PgConnection,
    id: &str,
) -> sqlx::Result<Option<(String, Vec<String>, bool)>> {
    let listed = Query::select()
        .column("id")
        .from(TABLE)
        .and_where(Expr::col("tailnet_device").equals((DEVICES, "id")))
        .take();
    let (sql, args) = Query::select()
        .column("name")
        .expr(host_addresses(Expr::col((DEVICES, "addresses"))))
        .expr(Expr::exists(listed))
        .from(DEVICES)
        .and_where(Expr::col("id").eq(id))
        .and_where(Expr::col("gone_since").is_null())
        .build_sqlx(PostgresQueryBuilder);
    sqlx::query_as_with(AssertSqlSafe(sql), args)
        .fetch_optional(tx)
        .await
}

/// Write the whole device in one statement, so an overlapping address refuses the batch.
pub(super) async fn insert_device_addresses(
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
        .returning(Query::returning().exprs([
            Expr::col("id"),
            Expr::cust_with_expr("$1 AS network", Expr::cust(SHOWN)),
            Expr::col("name"),
            Expr::col("created_at"),
            Expr::col("last_request_at"),
            Expr::col("tailnet_device"),
        ]))
        .build_sqlx(PostgresQueryBuilder);
    sqlx::query_as_with(AssertSqlSafe(sql), args)
        .fetch_all(tx)
        .await
}

/// The entry that admits `caller`, if one does, noting when it last made a request. Entries never
/// overlap, so at most one does.
pub async fn admits(pool: &PgPool, caller: IpAddr) -> sqlx::Result<Option<Uuid>> {
    let (sql, args) = Query::update()
        .table(TABLE)
        .value("last_request_at", Expr::current_timestamp())
        .and_where(covers_address(&caller.to_string()))
        .returning_col("id")
        .build_sqlx(PostgresQueryBuilder);
    sqlx::query_scalar_with(AssertSqlSafe(sql), args)
        .fetch_optional(pool)
        .await
}

/// Whether an entry still covers `caller`, without noting a request: an open websocket asks this,
/// and holding one open is not making requests.
pub async fn covers(pool: &PgPool, caller: IpAddr) -> sqlx::Result<bool> {
    let entry = Query::select()
        .column("id")
        .from(TABLE)
        .and_where(covers_address(&caller.to_string()))
        .take();
    let (sql, args) = Query::select()
        .expr(Expr::exists(entry))
        .build_sqlx(PostgresQueryBuilder);
    sqlx::query_scalar_with(AssertSqlSafe(sql), args)
        .fetch_one(pool)
        .await
}
