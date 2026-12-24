//! Save one AMS run and its interval revisions under the material stream lock.

use sea_query::{
    Expr, ExprTrait, OnConflict, Order, PostgresQueryBuilder, Query, extension::postgres::PgExpr,
};
use sea_query_sqlx::SqlxBinder;
use sqlx::{AssertSqlSafe, PgConnection};
use uuid::Uuid;

use super::{Run, Spot};
use crate::printers::materials::{self, Fact, Location, Presence};
use crate::printers::status::Position;

const RUNS: &str = "ams_drying_runs";
const SPOTS: &str = "ams_drying_spots";

pub(super) async fn mask_ambiguous(
    db: &mut PgConnection,
    printer: Uuid,
    positions: &mut [Position],
) -> sqlx::Result<()> {
    let saved = materials::slot_rows(db, Some(printer)).await?;
    for position in positions {
        if let Some(slot) = saved
            .iter()
            .find(|s| s.holder == position.holder && s.position == position.position)
            && (matches!(slot.presence(), Presence::Detached | Presence::Unreported)
                || matches!(slot.presence(), Presence::Loaded(None)) && position.slot.tag.is_some())
        {
            position.slot.unreported = true;
        }
    }
    Ok(())
}

#[derive(sqlx::FromRow)]
struct HeldSpot {
    run_id: Uuid,
    #[sqlx(flatten)]
    spot: Spot,
}

pub(super) async fn open_runs(db: &mut PgConnection, printer: Uuid) -> sqlx::Result<Vec<Run>> {
    let (sql, args) = Query::select()
        .columns([
            "id",
            "holder",
            "unit_id",
            "unit_serial",
            "unit_name",
            "started_at",
            "ended_at",
            "temperature_celsius",
        ])
        .from(RUNS)
        .and_where(Expr::col("printer_id").eq(printer))
        .and_where(Expr::col("ended_at").is_null())
        .build_sqlx(PostgresQueryBuilder);
    let mut runs: Vec<Run> = sqlx::query_as_with(AssertSqlSafe(sql), args)
        .fetch_all(&mut *db)
        .await?;
    let (sql, args) = Query::select()
        .columns([
            "run_id",
            "id",
            "position",
            "present_from",
            "present_until",
            "tag_kind",
            "tag",
            "material",
            "color",
            "temperature_celsius",
            "last_confirmed_at",
            "uncertain",
            "material_revision",
        ])
        .from(SPOTS)
        .and_where(Expr::col("run_id").eq_any(runs.iter().map(|run| run.id)))
        .and_where(Expr::col("present_until").is_null())
        .order_by_columns([
            ("run_id", Order::Asc),
            ("present_from", Order::Asc),
            ("id", Order::Asc),
        ])
        .build_sqlx(PostgresQueryBuilder);
    let mut spots: Vec<HeldSpot> = sqlx::query_as_with(AssertSqlSafe(sql), args)
        .fetch_all(db)
        .await?;
    for run in &mut runs {
        let (its, others): (Vec<_>, Vec<_>) =
            spots.into_iter().partition(|held| held.run_id == run.id);
        run.spots = its.into_iter().map(|held| held.spot).collect();
        spots = others;
    }
    Ok(runs)
}

pub(super) async fn write(
    db: &mut PgConnection,
    printer: Uuid,
    run: &mut Run,
) -> sqlx::Result<bool> {
    save_run(db, printer, run).await?;
    let mut facts = Vec::new();
    for spot in &mut run.spots {
        let dirty = spot.dirty;
        save_spot(db, run.id, spot).await?;
        if dirty {
            facts.push(Fact::Drying {
                id: spot.id,
                revision: spot.material_revision,
                run: run.id,
                location: Location {
                    machine: printer,
                    holder: run.holder.clone(),
                    serial: run.unit_serial.clone(),
                    slot: spot.position,
                },
                unit_name: run.unit_name.clone(),
                tag: spot.tag_kind.clone().zip(
                    spot.tag
                        .as_deref()
                        .map(|tag| tag.trim().to_ascii_uppercase()),
                ),
                present_from: spot.present_from,
                present_until: spot.present_until,
                uncertain: spot.uncertain,
                target: if spot.present_until.is_none() {
                    run.temperature_celsius
                } else {
                    spot.temperature_celsius
                },
            });
        }
    }
    let changed = !facts.is_empty();
    materials::append(db, facts).await?;
    Ok(changed)
}

async fn save_run(db: &mut PgConnection, printer: Uuid, run: &Run) -> sqlx::Result<()> {
    let (sql, args) = Query::insert()
        .into_table(RUNS)
        .columns([
            "id",
            "printer_id",
            "holder",
            "unit_id",
            "unit_serial",
            "unit_name",
            "started_at",
            "ended_at",
            "temperature_celsius",
        ])
        .values([
            Expr::val(run.id),
            Expr::val(printer),
            Expr::val(run.holder.as_str()),
            Expr::val(run.unit_id),
            Expr::val(run.unit_serial.as_deref()),
            Expr::val(run.unit_name.as_str()),
            Expr::val(run.started_at),
            Expr::val(run.ended_at),
            Expr::val(run.temperature_celsius),
        ])
        .expect("each AMS run column has one value")
        .on_conflict(
            OnConflict::column("id")
                .update_columns(["ended_at", "temperature_celsius"])
                .value("updated_at", Expr::current_timestamp())
                .to_owned(),
        )
        .build_sqlx(PostgresQueryBuilder);
    sqlx::query_with(AssertSqlSafe(sql), args)
        .execute(db)
        .await?;
    Ok(())
}

async fn save_spot(db: &mut PgConnection, run: Uuid, spot: &mut Spot) -> sqlx::Result<()> {
    let (sql, args) = Query::insert()
        .into_table(SPOTS)
        .columns([
            "id",
            "run_id",
            "position",
            "present_from",
            "present_until",
            "tag_kind",
            "tag",
            "material",
            "color",
            "temperature_celsius",
            "last_confirmed_at",
            "uncertain",
            "material_revision",
        ])
        .values([
            Expr::val(spot.id),
            Expr::val(run),
            Expr::val(spot.position),
            Expr::val(spot.present_from),
            Expr::val(spot.present_until),
            Expr::val(spot.tag_kind.as_deref()),
            Expr::val(spot.tag.as_deref()),
            Expr::val(spot.material.as_deref()),
            Expr::val(spot.color.as_deref()),
            Expr::val(spot.temperature_celsius),
            Expr::val(spot.last_confirmed_at),
            Expr::val(spot.uncertain),
            Expr::val(i32::from(spot.dirty)),
        ])
        .expect("each AMS interval column has one value")
        .on_conflict(
            OnConflict::column("id")
                .update_columns([
                    "present_until",
                    "temperature_celsius",
                    "last_confirmed_at",
                    "uncertain",
                ])
                .value(
                    "material_revision",
                    Expr::col((SPOTS, "material_revision"))
                        .add(Expr::col(("excluded", "material_revision"))),
                )
                .to_owned(),
        )
        .returning_col("material_revision")
        .build_sqlx(PostgresQueryBuilder);
    spot.material_revision = sqlx::query_scalar_with(AssertSqlSafe(sql), args)
        .fetch_one(db)
        .await?;
    spot.dirty = false;
    Ok(())
}
