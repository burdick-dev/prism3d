use chrono::{DateTime, SecondsFormat, Utc};
use serde::Serialize;
use sqlx::{PgConnection, SqliteConnection, types::Json};
use uuid::Uuid;

use crate::database::Transaction;
use crate::printers::status::{Position, SlotTag};

use super::{last_of_each, uncertain_report};

/// Keep the conflict rule identical for the typed PostgreSQL arrays and the
/// SQLite JSON input. A percentage change isn't a move; even an empty slot
/// is new evidence when reporting resumes.
macro_rules! upsert_sql {
    ($incoming:literal, $first:literal) => {
        concat!(
            "insert into printer_positions as previous
                (printer_id, holder, unit_id, unit_serial, unit_model, label, position, attached,
                 loaded, material, color, brand, product, tag_kind, tag, note, remaining, unreported,
                 occupancy_recorded, seen_at) ",
            $incoming,
            " on conflict (printer_id, holder, position) do update set
                unit_id = excluded.unit_id, unit_serial = excluded.unit_serial,
                unit_model = excluded.unit_model, label = excluded.label, attached = true,
                loaded = excluded.loaded, material = excluded.material, color = excluded.color,
                brand = excluded.brand, product = excluded.product, tag_kind = excluded.tag_kind,
                tag = excluded.tag, note = excluded.note, remaining = excluded.remaining,
                unreported = excluded.unreported, occupancy_recorded = true, report_lost = false,
                seen_at = case
                    when excluded.unreported then previous.seen_at
                    when ",
            $first,
            " or previous.unreported or previous.report_lost or not previous.attached
                         or not previous.occupancy_recorded or
                        (previous.loaded, previous.material, previous.color, previous.brand,
                         previous.product, previous.tag_kind, previous.tag, previous.unit_serial)
                        is distinct from
                        (excluded.loaded, excluded.material, excluded.color, excluded.brand,
                         excluded.product, excluded.tag_kind, excluded.tag, excluded.unit_serial)
                    then excluded.seen_at
                    else previous.seen_at end"
        )
    };
}

const POSTGRES: &str = upsert_sql!(
    "select $1, incoming.*, true, $19 from unnest(
        $2::text[], $3::int[], $4::text[], $5::text[], $6::text[], $7::int[], $8::bool[],
        $9::bool[], $10::text[], $11::text[], $12::text[], $13::text[], $14::text[],
        $15::text[], $16::text[], $17::float8[], $18::bool[]) as incoming",
    "$20"
);

// WHERE disambiguates the JOIN and UPSERT uses of ON in INSERT … SELECT.
const SQLITE: &str = upsert_sql!(
    "select ?1, value ->> '$.holder', value ->> '$.unit_id', value ->> '$.unit_serial',
        value ->> '$.unit_model', value ->> '$.label', value ->> '$.position', true,
        value ->> '$.loaded', value ->> '$.material', value ->> '$.color', value ->> '$.brand',
        value ->> '$.product', value ->> '$.tag_kind', value ->> '$.tag', value ->> '$.note',
        value ->> '$.remaining', value ->> '$.unreported', true, ?3 from json_each(?2) where true",
    "?4"
);

#[derive(Serialize)]
struct Incoming<'a> {
    holder: &'a str,
    unit_id: Option<i32>,
    unit_serial: Option<&'a str>,
    unit_model: Option<&'a str>,
    label: Option<&'a str>,
    position: i32,
    loaded: bool,
    material: Option<&'a str>,
    color: Option<&'a str>,
    brand: Option<&'a str>,
    product: Option<&'a str>,
    tag_kind: Option<&'a str>,
    tag: Option<&'a str>,
    note: Option<&'a str>,
    remaining: Option<f64>,
    unreported: bool,
}

impl<'a> Incoming<'a> {
    fn from_report(p: &'a Position, reported: &[Position]) -> Self {
        let slot = &p.slot;
        let filament = slot.filament.as_ref().filter(|_| slot.loaded);
        let tag = held_tag(p);
        Self {
            holder: &p.holder,
            unit_id: p.unit_id,
            unit_serial: p.unit_serial.as_deref(),
            unit_model: p.unit_model.as_deref(),
            label: p.label.as_deref(),
            position: p.position,
            loaded: slot.loaded,
            material: slot.material.as_deref().filter(|_| slot.loaded),
            color: slot.color.as_deref().filter(|_| slot.loaded),
            brand: filament.and_then(|f| f.brand.as_deref()),
            product: filament.and_then(|f| f.name.as_deref()),
            tag_kind: tag.map(|t| t.kind.as_str()),
            tag: tag.map(|t| t.value.as_str()),
            note: p.note.as_deref(),
            remaining: slot.remaining.filter(|_| slot.loaded && !slot.unreported),
            unreported: uncertain_report(p, reported),
        }
    }
}

pub(super) fn held_tag(position: &Position) -> Option<&SlotTag> {
    position.slot.tag.as_ref().filter(|_| position.slot.loaded)
}

pub(super) async fn write(
    tx: &mut Transaction<'_>,
    printer: Uuid,
    reported: &[Position],
    observed_at: DateTime<Utc>,
    first: bool,
) -> sqlx::Result<()> {
    let sent: Vec<_> = last_of_each(reported)
        .into_iter()
        .map(|p| Incoming::from_report(p, reported))
        .collect();
    match tx {
        Transaction::Postgres(tx) => postgres(tx, printer, &sent, observed_at, first).await,
        Transaction::Sqlite(tx, _) => sqlite(tx, printer, &sent, observed_at, first).await,
    }
}

async fn postgres(
    tx: &mut PgConnection,
    printer: Uuid,
    sent: &[Incoming<'_>],
    observed_at: DateTime<Utc>,
    first: bool,
) -> sqlx::Result<()> {
    // PostgreSQL zips arrays with nullable elements that the builder's binder cannot encode.
    // ast-grep-ignore: owner-handwritten-query
    sqlx::query(POSTGRES)
        .bind(printer)
        .bind(sent.iter().map(|p| p.holder).collect::<Vec<_>>())
        .bind(sent.iter().map(|p| p.unit_id).collect::<Vec<_>>())
        .bind(sent.iter().map(|p| p.unit_serial).collect::<Vec<_>>())
        .bind(sent.iter().map(|p| p.unit_model).collect::<Vec<_>>())
        .bind(sent.iter().map(|p| p.label).collect::<Vec<_>>())
        .bind(sent.iter().map(|p| p.position).collect::<Vec<_>>())
        .bind(vec![true; sent.len()])
        .bind(sent.iter().map(|p| p.loaded).collect::<Vec<_>>())
        .bind(sent.iter().map(|p| p.material).collect::<Vec<_>>())
        .bind(sent.iter().map(|p| p.color).collect::<Vec<_>>())
        .bind(sent.iter().map(|p| p.brand).collect::<Vec<_>>())
        .bind(sent.iter().map(|p| p.product).collect::<Vec<_>>())
        .bind(sent.iter().map(|p| p.tag_kind).collect::<Vec<_>>())
        .bind(sent.iter().map(|p| p.tag).collect::<Vec<_>>())
        .bind(sent.iter().map(|p| p.note).collect::<Vec<_>>())
        .bind(sent.iter().map(|p| p.remaining).collect::<Vec<_>>())
        .bind(sent.iter().map(|p| p.unreported).collect::<Vec<_>>())
        .bind(observed_at)
        .bind(first)
        .execute(tx)
        .await
        .map(drop)
}

async fn sqlite(
    tx: &mut SqliteConnection,
    printer: Uuid,
    sent: &[Incoming<'_>],
    observed_at: DateTime<Utc>,
    first: bool,
) -> sqlx::Result<()> {
    // Keep the same UPSERT conflict rule as PostgreSQL, with one bound batch.
    // ast-grep-ignore: owner-handwritten-query
    sqlx::query(SQLITE)
        .bind(printer)
        .bind(Json(sent))
        .bind(observed_at.to_rfc3339_opts(SecondsFormat::Micros, true))
        .bind(first)
        .execute(tx)
        .await
        .map(drop)
}
