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
use sqlx::PgConnection;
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
pub async fn yours(connection: &mut PgConnection, source: Source) -> Result<Yours, sqlx::Error> {
    let tags: Vec<(String, String)> = sqlx::query_as(
        "select t.value, s.code from spool_tags t join spools s on s.id = t.spool_id \
         where t.released_at is null and t.kind = 'nfc' order by s.number",
    )
    .fetch_all(&mut *connection)
    .await?;
    Ok(Yours {
        places: places(connection).await?,
        printers: sqlx::query_scalar("select name from printers order by name")
            .fetch_all(&mut *connection)
            .await?,
        imported: sqlx::query_as(
            "select i.source_id, s.code from spool_imports i join spools s on s.id = i.spool_id \
             where i.source = $1",
        )
        .bind(source_name(source))
        .fetch_all(&mut *connection)
        .await?
        .into_iter()
        .collect(),
        tags: tags
            .into_iter()
            .map(|(uid, code)| (tag_key(&uid), code))
            .collect::<HashMap<_, _>>(),
        hand_added: hand_added(connection).await?,
        reusable_spools: reusable_spools(connection).await?,
    })
}

#[derive(sqlx::FromRow)]
struct PlaceRow {
    id: Uuid,
    code: String,
    name: String,
    kind: String,
    spools: i64,
}

/// Every place but the used-up one, in your order, named as Places names it.
async fn places(connection: &mut PgConnection) -> Result<Vec<YourPlace>, sqlx::Error> {
    let rows: Vec<PlaceRow> = sqlx::query_as(
        "select p.id, p.code, place_name(p.name, p.label, pr.name) as name, p.kind, \
         (select count(*) from spools s where s.place_id = p.id and s.archived_at is null) \
         as spools from places p left join printers pr on pr.id = p.printer_id \
         where p.kind in ('shelf', 'cabinet', 'dryer', 'ams', 'external') \
         order by p.position, lower(place_name(p.name, p.label, pr.name)), p.id",
    )
    .fetch_all(connection)
    .await?;
    Ok(rows
        .into_iter()
        .map(|row| YourPlace {
            id: row.id,
            code: row.code,
            name: row.name,
            kind: row.kind,
            spools: row.spools,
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
    let rows: Vec<HandAddedRow> = sqlx::query_as(
        "select s.code, s.catalog_id::text as color_id, s.starting_weight_grams as starting, \
         s.remaining_weight_grams as remaining from spools s \
         where s.archived_at is null and not s.on_order and s.catalog_id is not null \
         and not exists (select 1 from spool_imports i where i.spool_id = s.id) order by s.number",
    )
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
    let rows: Vec<ReusableRow> = sqlx::query_as(
        "select id, name, empty_weight_grams as empty from reusable_spool_types \
         order by lower(name), id",
    )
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
