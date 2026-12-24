//! What you already have, read for the import preview: places, printers, spools earlier imports
//! added, linked tags, hand-added spools in stock, and reusable spool types.

use std::collections::HashMap;

use filament::import::Source;
use filament::import::plan::HandAdded;
use filament::import::plan::ReusableSpool;
use filament::import::plan::YourPlace;
use filament::import::plan::Yours;
use filament::import::plan::tag_key;
use rust_decimal::Decimal;
use sea_query::{Expr, ExprTrait, Func, JoinType, Order, PostgresQueryBuilder, Query};
use sea_query_sqlx::SqlxBinder;
use sqlx::{AssertSqlSafe, PgConnection};
use uuid::Uuid;

/// The value `spool_imports.source` stores for `source`.
pub fn source_name(source: Source) -> &'static str {
    match source {
        Source::Spoolman => "spoolman",
        Source::FilamentProfiles => "filament_profiles",
    }
}

/// Read on `connection`, so the import reads it in the transaction it stores in. A file's tags are
/// NFC tags, so only your NFC tags are compared with them: an RFID tag is never the same tag.
pub async fn yours(
    connection: &mut PgConnection,
    source: Source,
    mode: crate::Mode,
) -> Result<Yours, sqlx::Error> {
    let tags = tags(connection).await?;
    Ok(Yours {
        places: places(connection).await?,
        printers: if mode.has_printers() {
            printers(connection).await?
        } else {
            Vec::new()
        },
        imported: imported(connection, source).await?.into_iter().collect(),
        tags: tags
            .into_iter()
            .map(|(uid, code)| (tag_key(&uid), code))
            .collect::<HashMap<_, _>>(),
        hand_added: hand_added(connection).await?,
        reusable_spools: reusable_spools(connection).await?,
    })
}

async fn tags(connection: &mut PgConnection) -> sqlx::Result<Vec<(String, String)>> {
    let (sql, args) = Query::select()
        .columns([("t", "value"), ("s", "code")])
        .from_as("spool_tags", "t")
        .join_as(
            JoinType::InnerJoin,
            "spools",
            "s",
            Expr::col(("s", "id")).eq(Expr::col(("t", "spool_id"))),
        )
        .and_where(Expr::col(("t", "released_at")).is_null())
        .and_where(Expr::col(("t", "kind")).eq("nfc"))
        .order_by(("s", "number"), Order::Asc)
        .build_sqlx(PostgresQueryBuilder);
    sqlx::query_as_with(AssertSqlSafe(sql), args)
        .fetch_all(connection)
        .await
}

async fn printers(connection: &mut PgConnection) -> sqlx::Result<Vec<String>> {
    let (sql, args) = Query::select()
        .column("name")
        .from("filament_machine_display")
        .order_by("name", Order::Asc)
        .build_sqlx(PostgresQueryBuilder);
    sqlx::query_scalar_with(AssertSqlSafe(sql), args)
        .fetch_all(connection)
        .await
}

async fn imported(
    connection: &mut PgConnection,
    source: Source,
) -> sqlx::Result<Vec<(String, String)>> {
    let (sql, args) = Query::select()
        .columns([("i", "source_id"), ("s", "code")])
        .from_as("spool_imports", "i")
        .join_as(
            JoinType::InnerJoin,
            "spools",
            "s",
            Expr::col(("s", "id")).eq(Expr::col(("i", "spool_id"))),
        )
        .and_where(Expr::col(("i", "source")).eq(source_name(source)))
        .build_sqlx(PostgresQueryBuilder);
    sqlx::query_as_with(AssertSqlSafe(sql), args)
        .fetch_all(connection)
        .await
}

#[derive(sqlx::FromRow)]
struct PlaceRow {
    id: Uuid,
    code: String,
    name: String,
    kind: String,
}

/// Every place but the used-up one, in your order, named as Places names it.
async fn places(connection: &mut PgConnection) -> Result<Vec<YourPlace>, sqlx::Error> {
    let (sql, args) = Query::select()
        .columns(["id", "code", "name", "kind"])
        .from("filament_places")
        .and_where(Expr::col("kind").is_in(["shelf", "cabinet", "dryer", "ams", "external"]))
        .order_by("position", Order::Asc)
        .order_by_expr(Func::lower(Expr::col("name")).into(), Order::Asc)
        .order_by("id", Order::Asc)
        .build_sqlx(PostgresQueryBuilder);
    let rows: Vec<PlaceRow> = sqlx::query_as_with(AssertSqlSafe(sql), args)
        .fetch_all(connection)
        .await?;
    Ok(rows
        .into_iter()
        .map(|row| YourPlace {
            id: row.id,
            code: row.code,
            name: row.name,
            kind: row.kind,
        })
        .collect())
}

#[derive(sqlx::FromRow)]
struct HandAddedRow {
    code: String,
    color_id: String,
    starting: Decimal,
    remaining: Decimal,
}

/// Spools in stock linked to a catalog color that no import added.
async fn hand_added(connection: &mut PgConnection) -> Result<Vec<HandAdded>, sqlx::Error> {
    let imported = Query::select()
        .expr(Expr::Constant(1.into()))
        .from("spool_imports")
        .and_where(Expr::col("spool_id").eq(Expr::col(("s", "id"))))
        .take();
    let (sql, args) = Query::select()
        .column(("s", "code"))
        .expr_as(
            Func::cast_as(Expr::col(("s", "catalog_id")), "text"),
            "color_id",
        )
        .expr_as(Expr::col(("s", "starting_weight_grams")), "starting")
        .expr_as(Expr::col(("s", "remaining_weight_grams")), "remaining")
        .from_as("spools", "s")
        .and_where(Expr::col(("s", "archived_at")).is_null())
        .and_where(Expr::col(("s", "on_order")).not())
        .and_where(Expr::col(("s", "catalog_id")).is_not_null())
        .and_where(Expr::not_exists(imported))
        .order_by(("s", "number"), Order::Asc)
        .build_sqlx(PostgresQueryBuilder);
    let rows: Vec<HandAddedRow> = sqlx::query_as_with(AssertSqlSafe(sql), args)
        .fetch_all(connection)
        .await?;
    Ok(rows
        .into_iter()
        .map(|row| HandAdded {
            code: row.code,
            color_id: row.color_id,
            starting_grams: row.starting,
            remaining_grams: row.remaining,
        })
        .collect())
}

#[derive(sqlx::FromRow)]
struct ReusableRow {
    id: Uuid,
    name: String,
    empty: Decimal,
}

async fn reusable_spools(connection: &mut PgConnection) -> Result<Vec<ReusableSpool>, sqlx::Error> {
    let (sql, args) = Query::select()
        .columns(["id", "name"])
        .expr_as(Expr::col("empty_weight_grams"), "empty")
        .from("reusable_spool_types")
        .order_by_expr(Func::lower(Expr::col("name")).into(), Order::Asc)
        .order_by("id", Order::Asc)
        .build_sqlx(PostgresQueryBuilder);
    let rows: Vec<ReusableRow> = sqlx::query_as_with(AssertSqlSafe(sql), args)
        .fetch_all(connection)
        .await?;
    Ok(rows
        .into_iter()
        .map(|row| ReusableSpool {
            id: row.id,
            name: row.name,
            empty_grams: row.empty.normalize(),
        })
        .collect())
}
