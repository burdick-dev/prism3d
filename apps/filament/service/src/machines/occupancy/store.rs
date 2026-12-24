use chrono::{DateTime, Utc};
use prism3d_contracts::machines::{MachineId, Position, ReportedTag};
use rust_decimal::Decimal;
use sea_query::{
    BinOper, CaseStatement, Expr, ExprTrait, Func, JoinType, OnConflict, Query,
    extension::postgres::PgExpr,
};
use uuid::Uuid;

use super::{Evidence, Observed, Recorded, SpotEvidence, normalized};
use crate::{
    database::{Engine, Transaction, query_tx},
    history::Change,
    printer_places,
};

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
    let statement = Query::select()
        .columns(RECORD_COLUMNS)
        .from(OCCUPANCY)
        .and_where(evidence_key(key))
        .take();
    query_tx!(tx, statement, query_as_with, fetch_optional)
}

pub(super) async fn advance_revision(
    tx: &mut Change<'_>,
    key: (Uuid, Uuid),
    revision: Decimal,
) -> sqlx::Result<()> {
    let statement = Query::update()
        .table(OCCUPANCY)
        .value("revision", revision)
        .and_where(evidence_key(key))
        .take();
    query_tx!(tx, statement, query_with, execute)?;
    Ok(())
}

pub(crate) async fn active_place(
    tx: &mut Change<'_>,
    machine: MachineId,
    position: &Position,
) -> sqlx::Result<Option<Uuid>> {
    let statement = Query::select()
        .column("place_id")
        .from("filament_slot_display")
        .and_where(Expr::col("printer_id").eq(Uuid::from(machine)))
        .and_where(Expr::col("holder").eq(position.holder.as_ref()))
        .and_where(Expr::col("unit_serial").binary(
            BinOper::Custom("IS NOT DISTINCT FROM"),
            position.unit_serial.as_ref().map(AsRef::as_ref),
        ))
        .and_where(Expr::col("position").eq(printer_places::number(position.slot.get())?))
        .take();
    query_tx!(tx, statement, query_scalar_with, fetch_optional)
}

pub(super) async fn historical_place(
    tx: &mut Change<'_>,
    serial: Option<&str>,
) -> sqlx::Result<Option<Uuid>> {
    // Only a serial independently identifies the same AMS when the original mount is gone.
    let statement = Query::select()
        .column("id")
        .from("places")
        .and_where(Expr::col("kind").eq("ams"))
        .and_where(Expr::col("unit_serial").eq(serial))
        .take();
    query_tx!(tx, statement, query_scalar_with, fetch_optional)
}

pub(super) async fn tagged_occupants_at(
    tx: &mut Change<'_>,
    kind: &str,
    tag: &str,
    at: DateTime<Utc>,
) -> sqlx::Result<Vec<Uuid>> {
    let statement = Query::select()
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
        .take();
    query_tx!(tx, statement, query_scalar_with, fetch_all)
}

pub(super) async fn local_occupants_at(
    tx: &mut Change<'_>,
    next: &Recorded,
    place: Uuid,
) -> sqlx::Result<Vec<Uuid>> {
    let ams_slot = CaseStatement::new().case(Expr::col(("p", "kind")).eq("ams"), next.position);
    let statement = Query::select()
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
        .take();
    query_tx!(tx, statement, query_scalar_with, fetch_all)
}

pub(super) async fn insert(
    tx: &mut Change<'_>,
    (source, fact): (Uuid, Uuid),
    record: &Recorded,
    place: Option<Uuid>,
    evidence: Evidence,
) -> sqlx::Result<()> {
    let statement = Query::insert()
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
        .take();
    query_tx!(tx, statement, query_with, execute)?;
    Ok(())
}

/// Return every row at the latest observation time; limiting to one would hide ambiguity.
pub(super) async fn latest_observations(
    tx: &mut Change<'_>,
    evidence: &SpotEvidence<'_>,
    exact: bool,
) -> sqlx::Result<Vec<Observed>> {
    let Transaction::Postgres(pg) = tx else {
        return latest_sqlite_observations(tx, evidence, exact).await;
    };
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
    .fetch_all(&mut **pg)
    .await
}

async fn latest_sqlite_observations(
    tx: &mut Change<'_>,
    evidence: &SpotEvidence<'_>,
    exact: bool,
) -> sqlx::Result<Vec<Observed>> {
    let spot = Expr::col("machine")
        .eq(Uuid::from(evidence.machine))
        .and(Expr::col("holder").eq(evidence.position.holder.as_ref()))
        .and(Expr::col("position").eq(printer_places::number(evidence.position.slot.get())?));
    let at = Expr::col("observed_at");
    let latest = Query::select()
        .expr(Func::max(at.clone()))
        .from(OCCUPANCY)
        .and_where(spot.clone())
        .and_where(if exact {
            at.clone().eq(evidence.at)
        } else {
            at.clone().lte(evidence.at)
        })
        .take();
    let statement = Query::select()
        .columns([
            "state",
            "serial",
            "tag_kind",
            "tag",
            "observed_at",
            "place_id",
            "spool_id",
            "unassigned",
        ])
        .from(OCCUPANCY)
        .and_where(spot)
        .and_where(at.eq(Expr::from(latest)))
        .take();
    query_tx!(tx, statement, query_as_with, fetch_all)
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
    let statement = Query::select().expr(Expr::exists(matching)).take();
    query_tx!(tx, statement, query_scalar_with, fetch_one)
}

pub(super) async fn queue_reconciliation(
    tx: &mut Change<'_>,
    record: &Recorded,
) -> sqlx::Result<()> {
    const KEYS: [&str; 2] = ["usage_source", "usage_fact"];
    let matches_machine = match tx.engine() {
        Engine::Postgres => Func::cast_as(
            Expr::col("usage_evidence").cast_json_field("machine"),
            "uuid",
        )
        .eq(record.machine),
        Engine::Sqlite => {
            Expr::cust("json_extract(usage_evidence, '$.machine')").eq(record.machine.to_string())
        }
    };
    let pending = Query::select()
        .columns(KEYS)
        .from("spool_prints")
        .and_where(Expr::col("attribution_gap").eq("occupancy"))
        .and_where(Expr::col("holder").eq(record.holder.as_str()))
        .and_where(Expr::col("position").eq(record.position))
        .and_where(Expr::col("usage_at").eq(record.observed_at))
        .and_where(matches_machine)
        .take();
    let statement = Query::insert()
        .into_table("filament_usage_reconcile")
        .columns(KEYS)
        .select_from(pending)
        .expect("the pending query selects the reconciliation key")
        .on_conflict(OnConflict::new().do_nothing().to_owned())
        .take();
    query_tx!(tx, statement, query_with, execute)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::database::Pool;

    #[tokio::test]
    async fn sqlite_keeps_every_tied_latest_observation_before_the_cutoff() {
        let sqlite = sqlx::SqlitePool::connect("sqlite::memory:").await.unwrap();
        sqlx::migrate!("./migrations/sqlite")
            .run(&sqlite)
            .await
            .unwrap();
        let pool = Pool::Sqlite(sqlite);
        let mut tx = pool.begin().await.unwrap();
        let machine = Uuid::from_u128(1);
        let source = Uuid::from_u128(2);
        let position = Position {
            holder: "external".try_into().unwrap(),
            unit_serial: None,
            slot: 1_u32.try_into().unwrap(),
        };
        let cutoff = "2025-05-12T01:02:03.100002Z".parse().unwrap();
        let tied = "2025-05-12T01:02:03.100001Z".parse().unwrap();
        let older = "2025-05-12T01:02:03.100000Z".parse().unwrap();
        let later = "2025-05-12T01:02:03.100003Z".parse().unwrap();
        for (fact, observed_at, state) in [
            (3, tied, "loaded"),
            (4, older, "unreported"),
            (5, tied, "empty"),
            (6, later, "detached"),
        ] {
            let record = Recorded {
                revision: Decimal::ONE,
                machine,
                holder: "external".into(),
                serial: None,
                position: 1,
                observed_at,
                state: state.into(),
                tag_kind: None,
                tag: None,
            };
            insert(
                &mut tx,
                (source, Uuid::from_u128(fact)),
                &record,
                None,
                Evidence::MissingSpool,
            )
            .await
            .unwrap();
        }
        let evidence = SpotEvidence {
            machine: machine.into(),
            position: &position,
            at: cutoff,
            tag: None,
        };
        let mut actual: Vec<_> = latest_observations(&mut tx, &evidence, false)
            .await
            .unwrap()
            .into_iter()
            .map(|row| (row.state, row.observed_at))
            .collect();
        actual.sort();
        assert_eq!(
            actual,
            [("empty".to_owned(), tied), ("loaded".to_owned(), tied)]
        );
    }
}
