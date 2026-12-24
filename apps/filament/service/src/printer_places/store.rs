use prism3d_contracts::machines::materials_v1::{ActivePrint, Availability, CurrentMachine};
use sea_query::{
    BinOper, Expr, ExprTrait, Func, OnConflict, Order, Query, extension::postgres::PgFunc,
};
use serde_json::json;
use sqlx::types::Json;
use uuid::Uuid;

use super::{Ams, DisplaySlot, Tx};
use crate::database::{Engine, Transaction, query_tx};

const MACHINE_DISPLAY: &str = "filament_machine_display";
const SLOT_DISPLAY: &str = "filament_slot_display";
const AMS_FIELDS: [&str; 5] = [
    "printer_id",
    "unit_id",
    "unit_model",
    "position_count",
    "unit_serial",
];

pub(super) async fn remove_departed_machines(
    tx: &mut Tx<'_>,
    ids: Vec<Uuid>,
) -> sqlx::Result<bool> {
    let id = Expr::col("id");
    let departed = match tx.engine() {
        Engine::Postgres => id.ne(PgFunc::all(ids)),
        Engine::Sqlite => id.not_in_subquery(
            Query::select()
                .expr(Expr::cust("unhex(replace(input.value, '-', ''))"))
                .from_function(Func::cust("json_each").arg(json!(ids)), "input")
                .take(),
        ),
    };
    let statement = Query::delete()
        .from_table(MACHINE_DISPLAY)
        .and_where(departed)
        .take();
    let result = query_tx!(tx, statement, query_with, execute)?;
    Ok(result.rows_affected() > 0)
}

pub(super) async fn save_machine(tx: &mut Tx<'_>, machine: &CurrentMachine) -> sqlx::Result<bool> {
    let fields = ["name", "model", "status", "job_state"];
    let status = match machine.availability {
        Availability::Online => Some("available"),
        Availability::Offline => Some("unavailable"),
        Availability::Unknown => None,
    };
    let job = match machine.active_print {
        Some(ActivePrint::Printing) => Some("printing"),
        Some(ActivePrint::Paused) => Some("paused"),
        None => None,
    };
    let changed = match tx.engine() {
        Engine::Postgres => Expr::col(MACHINE_DISPLAY)
            .binary(BinOper::Custom("IS DISTINCT FROM"), Expr::col("excluded")),
        Engine::Sqlite => changed_fields(MACHINE_DISPLAY, fields),
    };
    let statement = Query::insert()
        .into_table(MACHINE_DISPLAY)
        .columns(["id"].into_iter().chain(fields))
        .values([
            Expr::val(Uuid::from(machine.id)),
            Expr::val(machine.name.as_str()),
            Expr::val(machine.model.as_deref()),
            Expr::val(status),
            Expr::val(job),
        ])
        .expect("the row includes a machine ID and all display fields")
        .on_conflict(
            OnConflict::column("id")
                .update_columns(fields)
                .action_and_where(changed)
                .to_owned(),
        )
        .take();
    let result = query_tx!(tx, statement, query_with, execute)?;
    Ok(result.rows_affected() > 0)
}

fn changed_fields(table: &'static str, fields: impl IntoIterator<Item = &'static str>) -> Expr {
    let fields: Vec<_> = fields.into_iter().collect();
    Expr::tuple(fields.iter().map(|&field| Expr::col((table, field)))).binary(
        BinOper::Custom("IS DISTINCT FROM"),
        Expr::tuple(
            fields
                .into_iter()
                .map(|field| Expr::col(("excluded", field))),
        ),
    )
}

fn new_place(
    engine: Engine,
    fields: impl IntoIterator<Item = &'static str>,
    values: impl IntoIterator<Item = Expr>,
) -> sea_query::InsertStatement {
    let (id, codes) = match engine {
        Engine::Postgres => (Func::cust("gen_random_uuid").into(), None),
        Engine::Sqlite => (Expr::val(Uuid::new_v4()), Some("code")),
    };
    Query::insert()
        .into_table("places")
        .columns(["id"].into_iter().chain(fields).chain(codes))
        .values(
            [id].into_iter()
                .chain(values)
                .chain(codes.map(|_| Expr::cust("(select code from available_place_code)"))),
        )
        .expect("a new place specifies one value for each column")
        .returning_col("id")
        .take()
}

pub(super) async fn external_place(
    tx: &mut Tx<'_>,
    name: String,
    machine: Uuid,
    holder: &str,
    label: &str,
) -> sqlx::Result<Uuid> {
    // The partial unique index must be recognized even with a cached generic plan.
    let conflict = OnConflict::columns(["printer_id", "holder"])
        .target_and_where(Expr::cust("kind = 'external'"))
        .update_columns(["name", "label"])
        .to_owned();
    let statement = new_place(
        tx.engine(),
        ["kind", "name", "printer_id", "holder", "label"],
        [
            Expr::val("external"),
            Expr::val(name),
            Expr::val(machine),
            Expr::val(holder),
            Expr::val(label),
        ],
    )
    .on_conflict(conflict)
    .take();
    query_tx!(tx, statement, query_scalar_with, fetch_one)
}

/// Follow a known serial across ports. An anonymous report may select a port only
/// if it does not have to guess between two serials.
pub(super) async fn known_ams(tx: &mut Tx<'_>, unit: &Ams<'_>) -> sqlx::Result<Option<Uuid>> {
    let port_matches = |table| {
        Expr::col((table, "printer_id"))
            .eq(unit.machine)
            .and(Expr::col((table, "unit_id")).eq(unit.port))
    };
    let other_at_port = Query::select()
        .expr(Expr::val(1_i32))
        .from_as("places", "o")
        .and_where(Expr::col(("o", "kind")).eq("ams"))
        .and_where(Expr::col(("o", "id")).ne(Expr::col(("places", "id"))))
        .and_where(port_matches("o"))
        .take();
    let serial = Expr::col(("places", "unit_serial"));
    let known_serial = Expr::val(unit.serial)
        .is_not_null()
        .and(serial.clone().eq(unit.serial));
    let anonymous = serial.clone().is_null().and(port_matches("places"));
    let sole_at_port = Expr::val(unit.serial)
        .is_null()
        .and(port_matches("places"))
        .and(Expr::exists(other_at_port).not());
    let statement = Query::select()
        .column(("places", "id"))
        .from("places")
        .and_where(Expr::col(("places", "kind")).eq("ams"))
        .and_where(known_serial.or(anonymous).or(sole_at_port))
        .order_by_expr(serial.is_null(), Order::Asc)
        .limit(1)
        .take();
    query_tx!(tx, statement, query_scalar_with, fetch_optional)
}

fn ams_values(unit: &Ams<'_>, serial: Expr) -> [Expr; 5] {
    [
        Expr::val(unit.machine),
        Expr::val(unit.port),
        Expr::val(unit.model),
        Expr::val(unit.size),
        serial,
    ]
}

pub(super) async fn update_ams(tx: &mut Tx<'_>, id: Uuid, unit: &Ams<'_>) -> sqlx::Result<()> {
    let serial = Func::coalesce([Expr::col("unit_serial"), Expr::val(unit.serial)]);
    let values = ams_values(unit, serial.into());
    let changed = Expr::tuple(AMS_FIELDS.map(Expr::col)).binary(
        BinOper::Custom("IS DISTINCT FROM"),
        Expr::tuple(values.clone()),
    );
    let statement = Query::update()
        .table("places")
        .values(AMS_FIELDS.into_iter().zip(values))
        .and_where(Expr::col("id").eq(id))
        .and_where(changed)
        .take();
    query_tx!(tx, statement, query_with, execute)?;
    Ok(())
}

pub(super) async fn insert_ams(
    tx: &mut Tx<'_>,
    name: String,
    unit: &Ams<'_>,
) -> sqlx::Result<Uuid> {
    let statement = new_place(
        tx.engine(),
        ["kind", "name"].into_iter().chain(AMS_FIELDS),
        [Expr::val("ams"), Expr::val(name)]
            .into_iter()
            .chain(ams_values(unit, Expr::val(unit.serial))),
    );
    query_tx!(tx, statement, query_scalar_with, fetch_one)
}

pub(super) async fn names(tx: &mut Tx<'_>) -> sqlx::Result<Vec<String>> {
    let statement = Query::select()
        .expr(Func::lower(Expr::col("name")))
        .from("places")
        .take();
    query_tx!(tx, statement, query_scalar_with, fetch_all)
}

pub(super) async fn write_slots(tx: &mut Tx<'_>, slots: &[DisplaySlot<'_>]) -> sqlx::Result<bool> {
    let Transaction::Postgres(pg) = tx else {
        return write_sqlite_slots(tx, slots).await;
    };
    // Apply both sides of the diff from one typed input; no-op polls don't invalidate the UI.
    // ast-grep-ignore: owner-handwritten-query
    sqlx::query_scalar(
        "with input as (select * from jsonb_populate_recordset(null::filament_slot_display, $1)),
         gone as (delete from filament_slot_display d where not exists (
             select from input i where (i.place_id, i.position) = (d.place_id, d.position))
             returning 1),
         saved as (insert into filament_slot_display select * from input
             on conflict (place_id, position) do update set
                 printer_id = excluded.printer_id, holder = excluded.holder, unit_id = excluded.unit_id,
                 unit_serial = excluded.unit_serial, seen_at = excluded.seen_at, loaded = excluded.loaded,
                 tag_kind = excluded.tag_kind, tag = excluded.tag, material = excluded.material,
                 brand = excluded.brand, product = excluded.product, color = excluded.color,
                 remaining = excluded.remaining, note = excluded.note
             where filament_slot_display is distinct from excluded returning 1)
         select exists(select from gone union all select from saved)",
    )
    .bind(Json(slots))
    .fetch_one(&mut **pg)
    .await
}

async fn write_sqlite_slots(tx: &mut Tx<'_>, slots: &[DisplaySlot<'_>]) -> sqlx::Result<bool> {
    let keys: Vec<_> = slots
        .iter()
        .map(|slot| (slot.place_id, slot.position))
        .collect();
    let retained = Query::select()
        .expr(Expr::cust("unhex(replace(input.value ->> 0, '-', ''))"))
        .expr(Expr::cust("input.value ->> 1"))
        .from_function(Func::cust("json_each").arg(json!(keys)), "input")
        .and_where(
            Expr::col((SLOT_DISPLAY, "place_id"))
                .eq(Expr::cust("unhex(replace(input.value ->> 0, '-', ''))")),
        )
        .and_where(Expr::col((SLOT_DISPLAY, "position")).eq(Expr::cust("input.value ->> 1")))
        .take();
    let statement = Query::delete()
        .from_table(SLOT_DISPLAY)
        .and_where(Expr::exists(retained).not())
        .take();
    let result = query_tx!(tx, statement, query_with, execute)?;
    let mut changed = result.rows_affected() > 0;
    // Keep each 16-column insert below SQLite's historical 999-bind limit.
    const SLOTS_PER_WRITE: usize = 60;
    for batch in slots.chunks(SLOTS_PER_WRITE) {
        let statement = sqlite_slot_batch(batch);
        let result = query_tx!(tx, statement, query_with, execute)?;
        changed |= result.rows_affected() > 0;
    }
    Ok(changed)
}

fn sqlite_slot_batch(slots: &[DisplaySlot<'_>]) -> sea_query::InsertStatement {
    const KEY: [&str; 2] = ["place_id", "position"];
    const FIELDS: [&str; 14] = [
        "printer_id",
        "holder",
        "unit_id",
        "unit_serial",
        "seen_at",
        "loaded",
        "tag_kind",
        "tag",
        "material",
        "brand",
        "product",
        "color",
        "remaining",
        "note",
    ];
    let mut statement = Query::insert();
    statement
        .into_table(SLOT_DISPLAY)
        .columns(KEY.into_iter().chain(FIELDS));
    for slot in slots {
        statement
            .values([
                Expr::val(slot.place_id),
                Expr::val(slot.position),
                Expr::val(slot.printer_id),
                Expr::val(slot.holder),
                Expr::val(slot.unit_id),
                Expr::val(slot.unit_serial),
                Expr::val(slot.seen_at),
                Expr::val(slot.loaded),
                Expr::val(slot.tag_kind),
                Expr::val(slot.tag),
                Expr::val(slot.material),
                Expr::val(slot.brand),
                Expr::val(slot.product),
                Expr::val(slot.color.as_deref()),
                Expr::val(slot.remaining),
                Expr::val(slot.note),
            ])
            .expect("a slot specifies one value for each column");
    }
    statement.on_conflict(
        OnConflict::columns(KEY)
            .update_columns(FIELDS)
            .action_and_where(changed_fields(SLOT_DISPLAY, FIELDS))
            .to_owned(),
    );
    statement
}

pub(super) async fn notify_places(tx: &mut Tx<'_>) -> sqlx::Result<()> {
    match tx {
        Transaction::Postgres(_) => {
            let statement = Query::select()
                .expr(
                    Func::cust("notify_filament_change")
                        .arg("places")
                        .arg(Expr::null()),
                )
                .take();
            query_tx!(tx, statement, query_with, execute)?;
        }
        Transaction::Sqlite(tx, _) => {
            // Like PostgreSQL NOTIFY, the invalidation is visible only on commit.
            // ast-grep-ignore: owner-handwritten-query
            sqlx::query("insert or ignore into filament_notices(notice) values ('places:')")
                .execute(&mut **tx)
                .await?;
        }
    }
    Ok(())
}
