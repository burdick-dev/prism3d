use chrono::{DateTime, Utc};
use prism3d_contracts::machines::{MachineId, Position, ReportedTag};
use rust_decimal::Decimal;
use sea_query::{
    BinOper, CaseStatement, Expr, ExprTrait, Func, JoinType, OnConflict, PostgresQueryBuilder,
    Query, extension::postgres::PgExpr,
};
use sea_query_sqlx::SqlxBinder;
use sqlx::{AssertSqlSafe, PgExecutor};
use uuid::Uuid;

use super::{Evidence, Observed, Recorded, SpotEvidence, normalized};
use crate::{history::Change, printer_places};

const OCCUPANCY: &str = "filament_occupancy_evidence";
const RECORD_COLUMNS: [&str; 9] = [
    "revision",
    "machine",
    "holder",
    "serial",
    "position",
    "observed_at",
    "state",
    "tag_kind",
    "tag",
];

fn evidence_key((source, fact): (Uuid, Uuid)) -> Expr {
    Expr::col("source")
        .eq(source)
        .and(Expr::col("fact").eq(fact))
}

pub(super) async fn recorded(
    tx: &mut Change<'_>,
    key: (Uuid, Uuid),
) -> sqlx::Result<Option<Recorded>> {
    let (sql, args) = Query::select()
        .columns(RECORD_COLUMNS)
        .from(OCCUPANCY)
        .and_where(evidence_key(key))
        .build_sqlx(PostgresQueryBuilder);
    sqlx::query_as_with(AssertSqlSafe(sql), args)
        .fetch_optional(&mut **tx)
        .await
}

pub(super) async fn advance_revision(
    tx: &mut Change<'_>,
    key: (Uuid, Uuid),
    revision: Decimal,
) -> sqlx::Result<()> {
    let (sql, args) = Query::update()
        .table(OCCUPANCY)
        .value("revision", revision)
        .and_where(evidence_key(key))
        .build_sqlx(PostgresQueryBuilder);
    sqlx::query_with(AssertSqlSafe(sql), args)
        .execute(&mut **tx)
        .await?;
    Ok(())
}

pub(crate) async fn active_place(
    db: impl PgExecutor<'_>,
    machine: MachineId,
    position: &Position,
) -> sqlx::Result<Option<Uuid>> {
    let (sql, args) = Query::select()
        .column("place_id")
        .from("filament_slot_display")
        .and_where(Expr::col("printer_id").eq(Uuid::from(machine)))
        .and_where(Expr::col("holder").eq(position.holder.as_ref()))
        .and_where(Expr::col("unit_serial").binary(
            BinOper::Custom("IS NOT DISTINCT FROM"),
            position.unit_serial.as_ref().map(AsRef::as_ref),
        ))
        .and_where(Expr::col("position").eq(printer_places::number(position.slot.get())?))
        .build_sqlx(PostgresQueryBuilder);
    sqlx::query_scalar_with(AssertSqlSafe(sql), args)
        .fetch_optional(db)
        .await
}

pub(super) async fn historical_place(
    tx: &mut Change<'_>,
    serial: Option<&str>,
) -> sqlx::Result<Option<Uuid>> {
    // Only a serial independently identifies the same AMS when the original mount is gone.
    let (sql, args) = Query::select()
        .column("id")
        .from("places")
        .and_where(Expr::col("kind").eq("ams"))
        .and_where(Expr::col("unit_serial").eq(serial))
        .build_sqlx(PostgresQueryBuilder);
    sqlx::query_scalar_with(AssertSqlSafe(sql), args)
        .fetch_optional(&mut **tx)
        .await
}

pub(super) async fn tagged_occupants_at(
    tx: &mut Change<'_>,
    kind: &str,
    tag: &str,
    at: DateTime<Utc>,
) -> sqlx::Result<Vec<Uuid>> {
    let (sql, args) = Query::select()
        .distinct()
        .column("spool_id")
        .from("spool_tags")
        .and_where(Expr::col("kind").eq(kind))
        .and_where(Expr::col("value").eq(tag))
        .and_where(Expr::col("created_at").lte(at))
        .and_where(
            Expr::col("released_at")
                .is_null()
                .or(Expr::col("released_at").gt(at)),
        )
        .limit(2)
        .build_sqlx(PostgresQueryBuilder);
    sqlx::query_scalar_with(AssertSqlSafe(sql), args)
        .fetch_all(&mut **tx)
        .await
}

pub(super) async fn local_occupants_at(
    tx: &mut Change<'_>,
    next: &Recorded,
    place: Uuid,
) -> sqlx::Result<Vec<Uuid>> {
    let ams_slot = CaseStatement::new().case(Expr::col(("p", "kind")).eq("ams"), next.position);
    let (sql, args) = Query::select()
        .distinct()
        .column(("v", "spool_id"))
        .from_as("filament_placement_visits", "v")
        .join_as(
            JoinType::InnerJoin,
            "places",
            "p",
            Expr::col(("p", "id")).equals(("v", "place_id")),
        )
        .and_where(Expr::col(("v", "place_id")).eq(place))
        .and_where(
            Expr::col(("v", "position")).binary(BinOper::Custom("IS NOT DISTINCT FROM"), ams_slot),
        )
        .and_where(Expr::col(("v", "entered_at")).lte(next.observed_at))
        .and_where(
            Expr::col(("v", "left_at"))
                .is_null()
                .or(Expr::col(("v", "left_at")).gt(next.observed_at)),
        )
        .limit(2)
        .build_sqlx(PostgresQueryBuilder);
    sqlx::query_scalar_with(AssertSqlSafe(sql), args)
        .fetch_all(&mut **tx)
        .await
}

pub(super) async fn insert(
    tx: &mut Change<'_>,
    (source, fact): (Uuid, Uuid),
    record: &Recorded,
    place: Option<Uuid>,
    evidence: Evidence,
) -> sqlx::Result<()> {
    let (sql, args) = Query::insert()
        .into_table(OCCUPANCY)
        .columns(["source", "fact"].into_iter().chain(RECORD_COLUMNS).chain([
            "place_id",
            "spool_id",
            "unassigned",
        ]))
        .values([
            Expr::val(source),
            Expr::val(fact),
            Expr::val(record.revision),
            Expr::val(record.machine),
            Expr::val(record.holder.as_str()),
            Expr::val(record.serial.as_deref()),
            Expr::val(record.position),
            Expr::val(record.observed_at),
            Expr::val(record.state.as_str()),
            Expr::val(record.tag_kind.as_deref()),
            Expr::val(record.tag.as_deref()),
            Expr::val(place),
            Expr::val(evidence.spool()),
            Expr::val(evidence.gap()),
        ])
        .expect("each occupancy evidence column has one value")
        .build_sqlx(PostgresQueryBuilder);
    sqlx::query_with(AssertSqlSafe(sql), args)
        .execute(&mut **tx)
        .await?;
    Ok(())
}

/// Return every row at the latest observation time; limiting to one would hide ambiguity.
pub(super) async fn latest_observations(
    tx: &mut Change<'_>,
    evidence: &SpotEvidence<'_>,
    exact: bool,
) -> sqlx::Result<Vec<Observed>> {
    // ast-grep-ignore: owner-handwritten-query
    sqlx::query_as(
        "select state, serial, tag_kind, tag, observed_at, place_id, spool_id, unassigned
         from filament_occupancy_evidence where (machine, holder, position) = ($1, $2, $3)
           and observed_at <= $4 and (not $5 or observed_at = $4)
         order by observed_at desc fetch first 1 row with ties",
    )
    .bind(Uuid::from(evidence.machine))
    .bind(evidence.position.holder.as_ref())
    .bind(printer_places::number(evidence.position.slot.get())?)
    .bind(evidence.at)
    .bind(exact)
    .fetch_all(&mut **tx)
    .await
}

pub(super) async fn also_observed_elsewhere(
    tx: &mut Change<'_>,
    evidence: &SpotEvidence<'_>,
    tag: &ReportedTag,
    at: DateTime<Utc>,
) -> sqlx::Result<bool> {
    let elsewhere =
        Expr::tuple(["machine", "holder", "position"].map(Expr::col)).ne(Expr::tuple([
            Expr::val(Uuid::from(evidence.machine)),
            Expr::val(evidence.position.holder.as_ref()),
            Expr::val(printer_places::number(evidence.position.slot.get())?),
        ]));
    let matching = Query::select()
        .expr(Expr::val(1_i32))
        .from(OCCUPANCY)
        .and_where(Expr::col("tag_kind").eq(tag.kind.as_str()))
        .and_where(Expr::col("tag").eq(normalized(&tag.value)))
        .and_where(Expr::col("observed_at").eq(at))
        .and_where(elsewhere)
        .take();
    let (sql, args) = Query::select()
        .expr(Expr::exists(matching))
        .build_sqlx(PostgresQueryBuilder);
    sqlx::query_scalar_with(AssertSqlSafe(sql), args)
        .fetch_one(&mut **tx)
        .await
}

pub(super) async fn queue_reconciliation(
    tx: &mut Change<'_>,
    record: &Recorded,
) -> sqlx::Result<()> {
    const KEYS: [&str; 2] = ["usage_source", "usage_fact"];
    let machine = Func::cast_as(
        Expr::col("usage_evidence").cast_json_field("machine"),
        "uuid",
    );
    let pending = Query::select()
        .columns(KEYS)
        .from("spool_prints")
        .and_where(Expr::col("attribution_gap").eq("occupancy"))
        .and_where(Expr::col("holder").eq(record.holder.as_str()))
        .and_where(Expr::col("position").eq(record.position))
        .and_where(Expr::col("usage_at").eq(record.observed_at))
        .and_where(machine.eq(record.machine))
        .take();
    let (sql, args) = Query::insert()
        .into_table("filament_usage_reconcile")
        .columns(KEYS)
        .select_from(pending)
        .expect("the pending query selects the reconciliation key")
        .on_conflict(OnConflict::new().do_nothing().to_owned())
        .build_sqlx(PostgresQueryBuilder);
    sqlx::query_with(AssertSqlSafe(sql), args)
        .execute(&mut **tx)
        .await?;
    Ok(())
}
