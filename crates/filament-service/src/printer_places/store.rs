use prism3d_contracts::machines::materials_v1::{ActivePrint, Availability, CurrentMachine};
use sea_query::{
    BinOper, Expr, ExprTrait, Func, OnConflict, Order, PostgresQueryBuilder, Query,
    extension::postgres::PgFunc,
};
use sea_query_sqlx::SqlxBinder;
use sqlx::{AssertSqlSafe, types::Json};
use uuid::Uuid;

use super::{Ams, DisplaySlot, Tx};

const MACHINE_DISPLAY: &str = "filament_machine_display";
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
    let (sql, args) = Query::delete()
        .from_table(MACHINE_DISPLAY)
        .and_where(Expr::col("id").ne(PgFunc::all(ids)))
        .build_sqlx(PostgresQueryBuilder);
    let result = sqlx::query_with(AssertSqlSafe(sql), args)
        .execute(&mut **tx)
        .await?;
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
    let changed = Expr::col(MACHINE_DISPLAY)
        .binary(BinOper::Custom("IS DISTINCT FROM"), Expr::col("excluded"));
    let (sql, args) = Query::insert()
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
        .build_sqlx(PostgresQueryBuilder);
    let result = sqlx::query_with(AssertSqlSafe(sql), args)
        .execute(&mut **tx)
        .await?;
    Ok(result.rows_affected() > 0)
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
    let (sql, args) = Query::insert()
        .into_table("places")
        .columns(["id", "kind", "name", "printer_id", "holder", "label"])
        .values([
            Func::cust("gen_random_uuid").into(),
            Expr::val("external"),
            Expr::val(name),
            Expr::val(machine),
            Expr::val(holder),
            Expr::val(label),
        ])
        .expect("the external holder specifies one value for each column")
        .on_conflict(conflict)
        .returning_col("id")
        .build_sqlx(PostgresQueryBuilder);
    sqlx::query_scalar_with(AssertSqlSafe(sql), args)
        .fetch_one(&mut **tx)
        .await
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
    let (sql, args) = Query::select()
        .column(("places", "id"))
        .from("places")
        .and_where(Expr::col(("places", "kind")).eq("ams"))
        .and_where(known_serial.or(anonymous).or(sole_at_port))
        .order_by_expr(serial.is_null(), Order::Asc)
        .limit(1)
        .build_sqlx(PostgresQueryBuilder);
    sqlx::query_scalar_with(AssertSqlSafe(sql), args)
        .fetch_optional(&mut **tx)
        .await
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
    let (sql, args) = Query::update()
        .table("places")
        .values(AMS_FIELDS.into_iter().zip(values))
        .and_where(Expr::col("id").eq(id))
        .and_where(changed)
        .build_sqlx(PostgresQueryBuilder);
    sqlx::query_with(AssertSqlSafe(sql), args)
        .execute(&mut **tx)
        .await?;
    Ok(())
}

pub(super) async fn insert_ams(
    tx: &mut Tx<'_>,
    name: String,
    unit: &Ams<'_>,
) -> sqlx::Result<Uuid> {
    let (sql, args) = Query::insert()
        .into_table("places")
        .columns(["id", "kind", "name"].into_iter().chain(AMS_FIELDS))
        .values(
            [
                Func::cust("gen_random_uuid").into(),
                Expr::val("ams"),
                Expr::val(name),
            ]
            .into_iter()
            .chain(ams_values(unit, Expr::val(unit.serial))),
        )
        .expect("the AMS specifies one value for each column")
        .returning_col("id")
        .build_sqlx(PostgresQueryBuilder);
    sqlx::query_scalar_with(AssertSqlSafe(sql), args)
        .fetch_one(&mut **tx)
        .await
}

pub(super) async fn names(tx: &mut Tx<'_>) -> sqlx::Result<Vec<String>> {
    let (sql, args) = Query::select()
        .expr(Func::lower(Expr::col("name")))
        .from("places")
        .build_sqlx(PostgresQueryBuilder);
    sqlx::query_scalar_with(AssertSqlSafe(sql), args)
        .fetch_all(&mut **tx)
        .await
}

pub(super) async fn write_slots(tx: &mut Tx<'_>, slots: &[DisplaySlot<'_>]) -> sqlx::Result<bool> {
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
    .fetch_one(&mut **tx)
    .await
}

pub(super) async fn notify_places(tx: &mut Tx<'_>) -> sqlx::Result<()> {
    let (sql, args) = Query::select()
        .expr(
            Func::cust("notify_filament_change")
                .arg("places")
                .arg(Expr::null()),
        )
        .build_sqlx(PostgresQueryBuilder);
    sqlx::query_with(AssertSqlSafe(sql), args)
        .execute(&mut **tx)
        .await?;
    Ok(())
}
