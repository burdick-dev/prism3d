//! The saved connection, its device snapshot and the addresses that follow those devices.

use sea_query::{BinOper, Expr, ExprTrait, Func, OnConflict, Order, PostgresQueryBuilder, Query};
use sea_query_sqlx::SqlxBinder;
use serde_json::json;
use sqlx::{AssertSqlSafe, PgConnection, PgPool};

use super::{Connection, Credential, Offered, ReadFailure, Tailnet};
use crate::network::store::{List, host_addresses};

const CONNECTION: &str = "tailscale_connection";
const DEVICES: &str = "tailnet_devices";
const ALLOWLIST: &str = List::SpoolmanAddresses.table();

/// Avoid repeated Tailscale requests from reloads or two sections opening together.
pub(super) async fn stale(pool: &PgPool) -> sqlx::Result<bool> {
    let tried_at = Expr::col("tried_at");
    let (sql, args) =
        Query::select()
            .expr(tried_at.clone().is_null().or(
                tried_at.lt(Expr::current_timestamp().sub(Expr::cust("INTERVAL '30 seconds'"))),
            ))
            .from(CONNECTION)
            .build_sqlx(PostgresQueryBuilder);
    let stale: Option<bool> = sqlx::query_scalar_with(AssertSqlSafe(sql), args)
        .fetch_optional(pool)
        .await?;
    Ok(stale == Some(true))
}

pub(super) async fn shown(pool: &PgPool) -> sqlx::Result<Option<Connection>> {
    let count = Query::select()
        .expr(Expr::col(sea_query::Asterisk).count())
        .from(DEVICES)
        .and_where(Expr::col("gone_since").is_null())
        .take();
    let (sql, args) = Query::select()
        .columns([
            "saved_at",
            "tailnet",
            "read_at",
            "read_failure",
            "read_failure_code",
        ])
        .expr_as(
            Expr::case(Expr::col("client_id").is_null(), "access_token").finally("oauth_client"),
            "kind",
        )
        .expr_as(count, "devices")
        .from(CONNECTION)
        .build_sqlx(PostgresQueryBuilder);
    sqlx::query_as_with(AssertSqlSafe(sql), args)
        .fetch_optional(pool)
        .await
}

pub(super) async fn save_credential(
    tx: &mut PgConnection,
    credential: &Credential,
) -> sqlx::Result<()> {
    let (sql, args) = Query::insert()
        .into_table(CONNECTION)
        .columns(["only_one", "client_id", "secret"])
        .values([
            Expr::val(true),
            Expr::val(credential.client_id.as_deref()),
            Expr::val(credential.secret.as_str()),
        ])
        .expect("each credential column has one value")
        .on_conflict(
            OnConflict::column("only_one")
                .update_columns(["client_id", "secret"])
                .value("saved_at", Expr::current_timestamp())
                .to_owned(),
        )
        .build_sqlx(PostgresQueryBuilder);
    sqlx::query_with(AssertSqlSafe(sql), args)
        .execute(tx)
        .await?;
    Ok(())
}

pub(super) async fn forget(tx: &mut PgConnection) -> sqlx::Result<()> {
    for table in [CONNECTION, DEVICES] {
        let (sql, args) = Query::delete()
            .from_table(table)
            .build_sqlx(PostgresQueryBuilder);
        sqlx::query_with(AssertSqlSafe(sql), args)
            .execute(&mut *tx)
            .await?;
    }
    Ok(())
}

pub(super) async fn has_credential(pool: &PgPool) -> sqlx::Result<bool> {
    let credential = Query::select().column("only_one").from(CONNECTION).take();
    let (sql, args) = Query::select()
        .expr(Expr::exists(credential))
        .build_sqlx(PostgresQueryBuilder);
    sqlx::query_scalar_with(AssertSqlSafe(sql), args)
        .fetch_one(pool)
        .await
}

pub(super) async fn devices(pool: &PgPool) -> sqlx::Result<Vec<Offered>> {
    let listed_as = Query::select()
        .column((ALLOWLIST, "name"))
        .from(ALLOWLIST)
        .and_where(Expr::col((ALLOWLIST, "tailnet_device")).equals((DEVICES, "id")))
        .limit(1)
        .take();
    let (sql, args) = Query::select()
        .columns(["id", "name", "os", "online", "last_seen"])
        .expr_as(
            host_addresses(Expr::col((DEVICES, "addresses"))),
            "addresses",
        )
        .expr_as(listed_as, "listed_as")
        .from(DEVICES)
        .and_where(Expr::col("gone_since").is_null())
        .order_by_expr(Func::lower(Expr::col("name")).into(), Order::Asc)
        .order_by("id", Order::Asc)
        .build_sqlx(PostgresQueryBuilder);
    sqlx::query_as_with(AssertSqlSafe(sql), args)
        .fetch_all(pool)
        .await
}

pub(super) async fn saved_credential(pool: &PgPool) -> sqlx::Result<Option<Credential>> {
    let (sql, args) = Query::select()
        .columns(["client_id", "secret"])
        .from(CONNECTION)
        .build_sqlx(PostgresQueryBuilder);
    let saved: Option<(Option<String>, String)> = sqlx::query_as_with(AssertSqlSafe(sql), args)
        .fetch_optional(pool)
        .await?;
    Ok(saved.map(|(client_id, secret)| Credential { client_id, secret }))
}

pub(super) async fn record_failure(
    tx: &mut PgConnection,
    failure: &ReadFailure,
) -> sqlx::Result<()> {
    let (sql, args) = Query::update()
        .table(CONNECTION)
        .value("read_failure", failure.to_string())
        .value("read_failure_code", failure.code())
        .value("tried_at", Expr::current_timestamp())
        .build_sqlx(PostgresQueryBuilder);
    sqlx::query_with(AssertSqlSafe(sql), args)
        .execute(tx)
        .await?;
    Ok(())
}

/// Save the whole device snapshot and move followed entries under the same transaction lock.
pub(super) async fn save_tailnet(tx: &mut PgConnection, tailnet: &Tailnet) -> sqlx::Result<()> {
    lock_network_lists(tx).await?;
    upsert_devices(tx, tailnet).await?;
    mark_gone(tx, tailnet).await?;
    rename_followed(tx).await?;
    add_followed_addresses(tx).await?;
    remove_old_addresses(tx).await?;
    let (sql, args) = Query::update()
        .table(CONNECTION)
        .value("tailnet", tailnet.name.as_deref())
        .value("read_at", Expr::current_timestamp())
        .value("tried_at", Expr::current_timestamp())
        .value("read_failure", None::<&str>)
        .value("read_failure_code", None::<&str>)
        .build_sqlx(PostgresQueryBuilder);
    sqlx::query_with(AssertSqlSafe(sql), args)
        .execute(tx)
        .await?;
    Ok(())
}

/// Use the same PostgreSQL advisory lock as the cross-list trigger, so the refresh's overlap
/// checks cannot race an entry or a proxy being added.
async fn lock_network_lists(tx: &mut PgConnection) -> sqlx::Result<()> {
    let key = Func::cust("hashtext").arg("trusted_proxies and spoolman_addresses");
    let (sql, args) = Query::select()
        .expr(Func::cust("pg_advisory_xact_lock").arg(key))
        .build_sqlx(PostgresQueryBuilder);
    sqlx::query_with(AssertSqlSafe(sql), args)
        .execute(tx)
        .await?;
    Ok(())
}

/// Expand one typed PostgreSQL JSON recordset into a single upsert, including each `inet[]`.
async fn upsert_devices(tx: &mut PgConnection, tailnet: &Tailnet) -> sqlx::Result<()> {
    let devices: Vec<serde_json::Value> = tailnet
        .devices
        .iter()
        .map(|device| {
            json!({
                "id": device.id,
                "name": device.name,
                "os": device.os,
                "addresses": device.addresses.iter().map(ToString::to_string).collect::<Vec<_>>(),
                "online": device.online,
                "last_seen": device.last_seen,
            })
        })
        .collect();
    // ast-grep-ignore: owner-handwritten-query
    sqlx::query(
        "insert into tailnet_devices (id, name, os, addresses, online, last_seen, gone_since) \
         select d.id, d.name, d.os, \
         array(select jsonb_array_elements_text(d.addresses)::inet), d.online, d.last_seen, null \
         from jsonb_to_recordset($1) as d(id text, name text, os text, addresses jsonb, \
         online boolean, last_seen timestamptz) \
         on conflict (id) do update set name = excluded.name, os = excluded.os, \
         addresses = excluded.addresses, online = excluded.online, \
         last_seen = excluded.last_seen, gone_since = null",
    )
    .bind(serde_json::Value::Array(devices))
    .execute(tx)
    .await?;
    Ok(())
}

async fn mark_gone(tx: &mut PgConnection, tailnet: &Tailnet) -> sqlx::Result<()> {
    let listed: Vec<String> = tailnet
        .devices
        .iter()
        .map(|device| device.id.clone())
        .collect();
    let (sql, args) = Query::update()
        .table(DEVICES)
        .value("gone_since", Expr::current_timestamp())
        .value("online", false)
        .and_where(Expr::col("gone_since").is_null())
        .and_where(Expr::cust_with_exprs(
            "$1 <> ALL($2::text[])",
            [Expr::col("id"), Expr::val(listed)],
        ))
        .build_sqlx(PostgresQueryBuilder);
    sqlx::query_with(AssertSqlSafe(sql), args)
        .execute(tx)
        .await?;
    Ok(())
}

async fn rename_followed(tx: &mut PgConnection) -> sqlx::Result<()> {
    let device_name = Expr::col((DEVICES, "name"));
    let (sql, args) = Query::update()
        .table(ALLOWLIST)
        .from(DEVICES)
        .value("name", device_name.clone())
        .and_where(Expr::col((ALLOWLIST, "tailnet_device")).equals((DEVICES, "id")))
        .and_where(Expr::col((ALLOWLIST, "name")).ne(device_name))
        .build_sqlx(PostgresQueryBuilder);
    sqlx::query_with(AssertSqlSafe(sql), args)
        .execute(tx)
        .await?;
    Ok(())
}

/// Leave an address that overlaps either list out rather than refusing the whole refresh.
async fn add_followed_addresses(tx: &mut PgConnection) -> sqlx::Result<()> {
    let address = Func::cust("network").arg(Expr::col("a"));
    let overlap = |table| {
        Expr::exists(
            Query::select()
                .column("id")
                .from(table)
                .and_where(Expr::col("network").binary(BinOper::Custom("&&"), address.clone()))
                .take(),
        )
    };
    let followed = Query::select()
        .column("id")
        .from(ALLOWLIST)
        .and_where(Expr::col("tailnet_device").equals((DEVICES, "id")))
        .take();
    let entries = Query::select()
        .expr(Func::cust("gen_random_uuid"))
        .expr(address.clone())
        .columns([(DEVICES, "name"), (DEVICES, "id")])
        .from(DEVICES)
        .from_function(
            Func::cust("unnest").arg(Expr::col((DEVICES, "addresses"))),
            "a",
        )
        .and_where(Expr::col((DEVICES, "gone_since")).is_null())
        .and_where(Expr::exists(followed))
        .and_where(overlap(ALLOWLIST).not())
        .and_where(overlap(List::TrustedProxies.table()).not())
        .take();
    let (sql, args) = Query::insert()
        .into_table(ALLOWLIST)
        .columns(["id", "network", "name", "tailnet_device"])
        .select_from(entries)
        .expect("the followed addresses query selects each insert column")
        .build_sqlx(PostgresQueryBuilder);
    sqlx::query_with(AssertSqlSafe(sql), args)
        .execute(tx)
        .await?;
    Ok(())
}

/// Delete only addresses absent from a present device's current network array. PostgreSQL's
/// `DELETE USING` joins the device and expands its own `inet[]` for the comparison.
async fn remove_old_addresses(tx: &mut PgConnection) -> sqlx::Result<()> {
    // ast-grep-ignore: owner-handwritten-query
    sqlx::query(
        "delete from spoolman_addresses s using tailnet_devices d \
         where s.tailnet_device = d.id and d.gone_since is null \
         and s.network <> all (array(select network(a) from unnest(d.addresses) a))",
    )
    .execute(tx)
    .await?;
    Ok(())
}
