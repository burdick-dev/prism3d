//! Apply a tailnet snapshot to the allowlist, within the transaction that recorded it.

use std::net::IpAddr;

use sea_query::{BinOper, Expr, ExprTrait, Func, PostgresQueryBuilder, Query, SelectStatement};
use sea_query_sqlx::SqlxBinder;
use sqlx::{AssertSqlSafe, PgConnection, types::Json};

use super::{DEVICES, TABLE, sqlite_device_entry};
use crate::database::{Engine, Transaction, now, query_tx};
use crate::network::store::List;
use crate::network::store::sqlite::Cidr;

/// Move entries for present devices; preserve entries for departed devices at their last addresses.
pub(crate) async fn refresh_followed(tx: &mut Transaction<'_>) -> sqlx::Result<()> {
    rename_followed(tx).await?;
    match tx {
        Transaction::Postgres(tx) => {
            add_postgres_followed(tx).await?;
            remove_postgres_old(tx).await
        }
        Transaction::Sqlite(..) => {
            add_sqlite_followed(tx).await?;
            remove_sqlite_old(tx).await
        }
    }
}

async fn rename_followed(tx: &mut Transaction<'_>) -> sqlx::Result<()> {
    let device_name = Expr::col((DEVICES, "name"));
    let statement = Query::update()
        .table(TABLE)
        .from(DEVICES)
        .value("name", device_name.clone())
        .and_where(Expr::col((TABLE, "tailnet_device")).equals((DEVICES, "id")))
        .and_where(Expr::col((TABLE, "name")).ne(device_name))
        .take();
    query_tx!(tx, statement, query_with, execute)?;
    Ok(())
}

fn present_followed() -> SelectStatement {
    let followed = Query::select()
        .column("id")
        .from(TABLE)
        .and_where(Expr::col("tailnet_device").equals((DEVICES, "id")))
        .take();
    Query::select()
        .from(DEVICES)
        .and_where(Expr::col((DEVICES, "gone_since")).is_null())
        .and_where(Expr::exists(followed))
        .take()
}

/// Skip addresses already covered by either list. PostgreSQL compares native CIDR ranges.
async fn add_postgres_followed(tx: &mut PgConnection) -> sqlx::Result<()> {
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
    let entries = present_followed()
        .expr(Func::cust("gen_random_uuid"))
        .expr(address.clone())
        .columns([(DEVICES, "name"), (DEVICES, "id")])
        .from_function(
            Func::cust("unnest").arg(Expr::col((DEVICES, "addresses"))),
            "a",
        )
        .and_where(overlap(TABLE).not())
        .and_where(overlap(List::TrustedProxies.table()).not())
        .take();
    let (sql, args) = Query::insert()
        .into_table(TABLE)
        .columns(["id", "network", "name", "tailnet_device"])
        .select_from(entries)
        .expect("the followed addresses query selects each insert column")
        .build_sqlx(PostgresQueryBuilder);
    sqlx::query_with(AssertSqlSafe(sql), args)
        .execute(tx)
        .await?;
    Ok(())
}

/// SQLite holds its writer lock throughout. Check existing entries before inserting any new ones,
/// so two followed devices claiming the same new address refuse the refresh rather than pick one.
async fn add_sqlite_followed(tx: &mut Transaction<'_>) -> sqlx::Result<()> {
    let statement = present_followed()
        .columns(["id", "name", "addresses"])
        .take();
    let devices: Vec<(String, String, Json<Vec<IpAddr>>)> =
        query_tx!(tx, statement, query_as_with, fetch_all)?;
    let mut additions = Vec::new();
    for (id, name, Json(addresses)) in &devices {
        for address in addresses {
            let network = Cidr::host(*address);
            if !sqlite_blocked(tx, &network).await? {
                additions.push((id, name, network));
            }
        }
    }
    if additions.is_empty() {
        return Ok(());
    }
    // PostgreSQL's default is the same for the whole transaction. Use one timestamp
    // here too, without needing a SQL statement with an unbounded number of parameters.
    let statement = Query::select().expr(now(Engine::Sqlite)).take();
    let at: String = query_tx!(tx, statement, query_scalar_with, fetch_one)?;
    for (id, name, network) in additions {
        let statement = sqlite_device_entry(&network, name, id, &at);
        query_tx!(tx, statement, query_with, execute)?;
    }
    Ok(())
}

async fn sqlite_blocked(tx: &mut Transaction<'_>, network: &Cidr) -> sqlx::Result<bool> {
    let blocked = network
        .exists_in(List::SpoolmanAddresses)
        .or(network.exists_in(List::TrustedProxies));
    let statement = Query::select().expr(blocked).take();
    query_tx!(tx, statement, query_scalar_with, fetch_one)
}

/// Compare only with the address array of the current, present device.
async fn remove_postgres_old(tx: &mut PgConnection) -> sqlx::Result<()> {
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

async fn remove_sqlite_old(tx: &mut Transaction<'_>) -> sqlx::Result<()> {
    // Device addresses are stored as canonical bare IPs, not CIDRs. Only host
    // entries for a present device can survive its next address snapshot.
    let replaced = Query::select()
        .column("id")
        .from(DEVICES)
        .and_where(Expr::col((TABLE, "tailnet_device")).equals((DEVICES, "id")))
        .and_where(Expr::col("gone_since").is_null())
        .and_where(Expr::cust(
            "NOT EXISTS (SELECT 1 FROM json_each(tailnet_devices.addresses) \
             WHERE spoolman_addresses.network = value || \
             CASE WHEN instr(value, ':') > 0 THEN '/128' ELSE '/32' END)",
        ))
        .take();
    let statement = Query::delete()
        .from_table(TABLE)
        .and_where(Expr::exists(replaced))
        .take();
    query_tx!(tx, statement, query_with, execute)?;
    Ok(())
}
