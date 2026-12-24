//! The saved connection, its device snapshot and the addresses that follow those devices.

use std::collections::HashSet;

use sea_query::{Expr, ExprTrait, Func, OnConflict, Order, Query};
use serde_json::json;
use sqlx::PgConnection;

use super::{Connection, Credential, Offered, ReadFailure, Tailnet};
use crate::database::{Engine, Pool, Transaction, now, query_pool, query_tx};
use crate::network::store::{List, host_addresses};
use crate::spoolman::addresses::refresh_followed;

const CONNECTION: &str = "tailscale_connection";
const DEVICES: &str = "tailnet_devices";
const ALLOWLIST: &str = List::SpoolmanAddresses.table();

/// Avoid repeated Tailscale requests from reloads or two sections opening together.
pub(super) async fn stale(pool: &Pool) -> sqlx::Result<bool> {
    let tried_at = Expr::col("tried_at");
    let expired = match pool.engine() {
        Engine::Postgres => tried_at
            .clone()
            .lt(Expr::current_timestamp().sub(Expr::cust("INTERVAL '30 seconds'"))),
        Engine::Sqlite => Expr::cust("julianday(tried_at) < julianday('now', '-30 seconds')"),
    };
    let statement = Query::select()
        .expr(tried_at.is_null().or(expired))
        .from(CONNECTION)
        .take();
    let stale: Option<bool> = query_pool!(pool, statement, query_scalar_with, fetch_optional)?;
    Ok(stale == Some(true))
}

pub(super) async fn shown(pool: &Pool) -> sqlx::Result<Option<Connection>> {
    let count = Query::select()
        .expr(Expr::col(sea_query::Asterisk).count())
        .from(DEVICES)
        .and_where(Expr::col("gone_since").is_null())
        .take();
    let statement = Query::select()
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
        .take();
    query_pool!(pool, statement, query_as_with, fetch_optional)
}

pub(super) async fn save_credential(
    tx: &mut Transaction<'_>,
    credential: &Credential,
) -> sqlx::Result<()> {
    let statement = Query::insert()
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
                .value("saved_at", now(tx.engine()))
                .to_owned(),
        )
        .take();
    query_tx!(tx, statement, query_with, execute)?;
    Ok(())
}

pub(super) async fn forget(tx: &mut Transaction<'_>) -> sqlx::Result<()> {
    for table in [CONNECTION, DEVICES] {
        let statement = Query::delete().from_table(table).take();
        query_tx!(tx, statement, query_with, execute)?;
    }
    Ok(())
}

pub(super) async fn has_credential(pool: &Pool) -> sqlx::Result<bool> {
    let credential = Query::select().column("only_one").from(CONNECTION).take();
    let statement = Query::select().expr(Expr::exists(credential)).take();
    query_pool!(pool, statement, query_scalar_with, fetch_one)
}

pub(super) async fn devices(pool: &Pool) -> sqlx::Result<Vec<Offered>> {
    let listed_as = Query::select()
        .column((ALLOWLIST, "name"))
        .from(ALLOWLIST)
        .and_where(Expr::col((ALLOWLIST, "tailnet_device")).equals((DEVICES, "id")))
        .limit(1)
        .take();
    let statement = Query::select()
        .columns(["id", "name", "os", "online", "last_seen"])
        .expr_as(
            host_addresses(pool.engine(), Expr::col((DEVICES, "addresses"))),
            "addresses",
        )
        .expr_as(listed_as, "listed_as")
        .from(DEVICES)
        .and_where(Expr::col("gone_since").is_null())
        .order_by_expr(Func::lower(Expr::col("name")).into(), Order::Asc)
        .order_by("id", Order::Asc)
        .take();
    query_pool!(pool, statement, query_as_with, fetch_all)
}

pub(super) async fn saved_credential(pool: &Pool) -> sqlx::Result<Option<Credential>> {
    let statement = Query::select()
        .columns(["client_id", "secret"])
        .from(CONNECTION)
        .take();
    let saved: Option<(Option<String>, String)> =
        query_pool!(pool, statement, query_as_with, fetch_optional)?;
    Ok(saved.map(|(client_id, secret)| Credential { client_id, secret }))
}

pub(super) async fn record_failure(
    tx: &mut Transaction<'_>,
    failure: &ReadFailure,
) -> sqlx::Result<()> {
    let statement = Query::update()
        .table(CONNECTION)
        .value("read_failure", failure.to_string())
        .value("read_failure_code", failure.code())
        .value("tried_at", now(tx.engine()))
        .take();
    query_tx!(tx, statement, query_with, execute)?;
    Ok(())
}

/// Save the whole device snapshot and move followed entries under the same transaction lock.
pub(super) async fn save_tailnet(tx: &mut Transaction<'_>, tailnet: &Tailnet) -> sqlx::Result<()> {
    lock_network_lists(tx).await?;
    match tx {
        Transaction::Postgres(tx) => upsert_postgres_devices(tx, tailnet).await?,
        Transaction::Sqlite(..) => upsert_sqlite_devices(tx, tailnet).await?,
    }
    mark_gone(tx, tailnet).await?;
    refresh_followed(tx).await?;
    let engine = tx.engine();
    let statement = Query::update()
        .table(CONNECTION)
        .value("tailnet", tailnet.name.as_deref())
        .value("read_at", now(engine))
        .value("tried_at", now(engine))
        .value("read_failure", None::<&str>)
        .value("read_failure_code", None::<&str>)
        .take();
    query_tx!(tx, statement, query_with, execute)?;
    Ok(())
}

/// Use the same PostgreSQL advisory lock as the cross-list trigger, so the refresh's overlap
/// checks cannot race an entry or a proxy being added.
async fn lock_network_lists(tx: &mut Transaction<'_>) -> sqlx::Result<()> {
    if matches!(tx, Transaction::Sqlite(..)) {
        // BEGIN IMMEDIATE already excludes competing writers.
        return Ok(());
    }
    let key = Func::cust("hashtext").arg("trusted_proxies and spoolman_addresses");
    let statement = Query::select()
        .expr(Func::cust("pg_advisory_xact_lock").arg(key))
        .take();
    query_tx!(tx, statement, query_with, execute)?;
    Ok(())
}

/// Expand one typed PostgreSQL JSON recordset into a single upsert, including each `inet[]`.
async fn upsert_postgres_devices(tx: &mut PgConnection, tailnet: &Tailnet) -> sqlx::Result<()> {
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

async fn upsert_sqlite_devices(tx: &mut Transaction<'_>, tailnet: &Tailnet) -> sqlx::Result<()> {
    let mut seen = HashSet::new();
    for device in &tailnet.devices {
        // The PostgreSQL batch also refuses duplicate device IDs instead of picking a winner.
        if !seen.insert(device.id.as_str()) {
            return Err(sqlx::Error::Protocol("duplicate tailnet device ID".into()));
        }
        let addresses: Vec<_> = device
            .addresses
            .iter()
            .map(|ip| ip.to_canonical())
            .collect();
        let statement = Query::insert()
            .into_table(DEVICES)
            .columns([
                "id",
                "name",
                "os",
                "addresses",
                "online",
                "last_seen",
                "gone_since",
            ])
            .values([
                Expr::val(device.id.as_str()),
                Expr::val(device.name.as_str()),
                Expr::val(device.os.as_str()),
                Expr::val(json!(addresses)),
                Expr::val(device.online),
                Expr::val(device.last_seen),
                Expr::val(None::<&str>),
            ])
            .expect("each device column has one value")
            .on_conflict(
                OnConflict::column("id")
                    .update_columns([
                        "name",
                        "os",
                        "addresses",
                        "online",
                        "last_seen",
                        "gone_since",
                    ])
                    .to_owned(),
            )
            .take();
        query_tx!(tx, statement, query_with, execute)?;
    }
    Ok(())
}

async fn mark_gone(tx: &mut Transaction<'_>, tailnet: &Tailnet) -> sqlx::Result<()> {
    let listed: Vec<_> = tailnet
        .devices
        .iter()
        .map(|device| device.id.clone())
        .collect();
    let engine = tx.engine();
    let absent = match engine {
        Engine::Postgres => Expr::cust_with_exprs(
            "$1 <> ALL($2::text[])",
            [Expr::col("id"), Expr::val(listed)],
        ),
        Engine::Sqlite => Expr::cust_with_exprs(
            "? NOT IN (SELECT value FROM json_each(?))",
            [Expr::col("id"), Expr::val(json!(listed))],
        ),
    };
    let statement = Query::update()
        .table(DEVICES)
        .value("gone_since", now(engine))
        .value("online", false)
        .and_where(Expr::col("gone_since").is_null())
        .and_where(absent)
        .take();
    query_tx!(tx, statement, query_with, execute)?;
    Ok(())
}
