//! Retain occupancy transitions and their exact timestamps independently of
//! display refreshes (notes, model text and percent).

use std::collections::BTreeMap;

use chrono::{DateTime, Utc};
use sea_query::{
    Asterisk, CommonTableExpression, Expr, ExprTrait, Func, JoinType, Query, TableRef,
};
use uuid::Uuid;

use crate::database::{Engine, Pool, Read, Transaction, query_pool, query_read, query_tx};
use crate::{
    postgres::{is_distinct_from, json},
    printers::usage::OccupancyStamps,
};

use super::feed::{Fact, Location, Presence, append};
use super::positions::{SlotRow, slot_rows};

const POSITIONS: &str = "printer_positions";

pub(in crate::printers) async fn has_ambiguous_positions(
    pool: &Pool,
    printer: Uuid,
) -> sqlx::Result<bool> {
    let ambiguous = Query::select()
        .expr(Expr::val(true))
        .from(POSITIONS)
        .and_where(Expr::col("printer_id").eq(printer))
        .and_where(Expr::col("attached"))
        .and_where(Expr::col("ambiguous_tag").or(Expr::col("ambiguous_holder")))
        .to_owned();
    query_pool!(
        pool,
        Query::select().expr(Expr::exists(ambiguous)),
        query_scalar_with,
        fetch_one
    )
}

/// A simultaneous tag or mount is not evidence of movement. Clear suppression only
/// on a fresh report of the position itself, not when another machine's report changes.
pub(in crate::printers) async fn suppress_ambiguity(
    db: &mut Transaction<'_>,
    printer: Uuid,
) -> sqlx::Result<bool> {
    let with = Query::with()
        .cte(duplicate_tags(db.engine()))
        .cte(duplicate_mounts())
        .cte(ambiguity_flags(db.engine(), printer))
        .to_owned();
    let flags = |table| {
        Expr::tuple([
            Expr::col((table, "ambiguous_tag")),
            Expr::col((table, "ambiguous_holder")),
        ])
    };
    let key = |table| {
        Expr::tuple([
            Expr::col((table, "printer_id")),
            Expr::col((table, "holder")),
            Expr::col((table, "position")),
        ])
    };
    let update = Query::update()
        .table(TableRef::from(POSITIONS).alias("p"))
        .from("flags")
        .value("ambiguous_tag", Expr::col(("flags", "ambiguous_tag")))
        .value("ambiguous_holder", Expr::col(("flags", "ambiguous_holder")))
        .and_where(key("p").eq(key("flags")))
        .and_where(is_distinct_from(flags("p"), flags("flags")))
        .with_cte(with)
        .take();
    let done = query_tx!(db, update, query_with, execute)?;
    Ok(done.rows_affected() > 0)
}

fn duplicate_tags(engine: Engine) -> CommonTableExpression {
    let tag = normalized_tag(engine, Expr::col("tag"));
    let query = Query::select()
        .column("tag_kind")
        .expr_as(tag.clone(), "tag")
        .from(POSITIONS)
        .and_where(Expr::col("attached"))
        .and_where(Expr::col("loaded"))
        .and_where(Expr::col("unreported").not())
        .and_where(Expr::col("report_lost").not())
        .and_where(Expr::col("tag").is_not_null())
        .group_by_col("tag_kind")
        .add_group_by([tag])
        .and_having(Expr::col(Asterisk).count().gt(1_i64))
        .to_owned();
    CommonTableExpression::new()
        .table_name("tags")
        .query(query)
        .to_owned()
}

fn duplicate_mounts() -> CommonTableExpression {
    // Count distinct mounts, not all the slots on one mount.
    let mounts = Query::select()
        .distinct()
        .columns(["unit_serial", "printer_id", "holder"])
        .from(POSITIONS)
        .and_where(Expr::col("attached"))
        .and_where(Expr::col("report_lost").not())
        .and_where(Expr::col("unit_serial").is_not_null())
        .take();
    let query = Query::select()
        .column("unit_serial")
        .from_subquery(mounts, "mounts")
        .group_by_col("unit_serial")
        .and_having(Expr::col(Asterisk).count().gt(1_i64))
        .to_owned();
    CommonTableExpression::new()
        .table_name("units")
        .query(query)
        .to_owned()
}

fn ambiguity_flags(engine: Engine, printer: Uuid) -> CommonTableExpression {
    let p = |col| Expr::col(("p", col));
    let other = p("printer_id").ne(printer);
    let tag = Expr::col(("tags", "tag"));
    let unit = Expr::col(("units", "unit_serial"));
    let query = Query::select()
        .columns([("p", "printer_id"), ("p", "holder"), ("p", "position")])
        .expr_as(
            tag.clone()
                .is_not_null()
                .or(other.clone().and(p("ambiguous_tag"))),
            "ambiguous_tag",
        )
        .expr_as(
            unit.clone()
                .is_not_null()
                .or(other.and(p("ambiguous_holder"))),
            "ambiguous_holder",
        )
        .from_as(POSITIONS, "p")
        .join(
            JoinType::LeftJoin,
            "tags",
            p("tag_kind")
                .eq(Expr::col(("tags", "tag_kind")))
                .and(normalized_tag(engine, p("tag")).eq(tag))
                .and(p("loaded"))
                .and(p("unreported").not()),
        )
        .join(JoinType::LeftJoin, "units", p("unit_serial").eq(unit))
        .and_where(p("attached"))
        .to_owned();
    CommonTableExpression::new()
        .table_name("flags")
        .query(query)
        .to_owned()
}

fn normalized_tag(engine: Engine, tag: Expr) -> Expr {
    let trim = match engine {
        Engine::Postgres => "btrim",
        Engine::Sqlite => "trim",
    };
    Func::upper(Func::cust(trim).arg(tag)).into()
}

pub(in crate::printers) async fn record_occupancy(
    db: &mut Transaction<'_>,
    before: &[SlotRow],
    observed_at: DateTime<Utc>,
) -> sqlx::Result<bool> {
    let after = slot_rows(db, None).await?;
    publish_occupancy(db, before, after, observed_at).await
}

pub(in crate::printers) async fn publish_occupancy(
    db: &mut Transaction<'_>,
    before: &[SlotRow],
    after: Vec<SlotRow>,
    observed_at: DateTime<Utc>,
) -> sqlx::Result<bool> {
    // The cursor's JSON fact and PostgreSQL's timestamp column are distinct
    // encodings; keep the equality stamp at the store's precision.
    let observed_at = DateTime::from_timestamp_micros(observed_at.timestamp_micros())
        .ok_or_else(|| sqlx::Error::protocol("invalid occupancy timestamp"))?;
    let (facts, keys) = occupancy_changes(before, &after, observed_at);
    if facts.is_empty() {
        return Ok(false);
    }
    stamp(db, &keys, observed_at).await?;
    append(db, facts).await?;
    Ok(true)
}

type SlotKey<'a> = (Uuid, &'a str, i32);

fn occupancy_changes<'a>(
    before: &[SlotRow],
    after: &'a [SlotRow],
    observed_at: DateTime<Utc>,
) -> (Vec<Fact>, Vec<SlotKey<'a>>) {
    let before: BTreeMap<_, _> = before.iter().map(|slot| (slot.key(), slot)).collect();
    let mut withdrawals = Vec::new();
    let mut tagged = Vec::new();
    let mut keys = Vec::new();
    for new in after {
        let previous = before.get(&new.key()).copied();
        if let Some(old) = previous.filter(|old| old.attached && old.location() != new.location()) {
            withdrawals.push(occupancy(old.location(), observed_at, Presence::Detached));
        }
        let presence = new.presence();
        if !is_new_evidence(previous, new, &presence) {
            continue;
        }
        keys.push(new.key());
        let pending = if matches!(presence, Presence::Loaded(Some(_))) {
            &mut tagged
        } else {
            &mut withdrawals
        };
        pending.push(occupancy(new.location(), observed_at, presence));
    }
    // Withdraw ambiguous or superseded evidence before offering positive tags.
    withdrawals.extend(tagged);
    (withdrawals, keys)
}

fn is_new_evidence(previous: Option<&SlotRow>, current: &SlotRow, presence: &Presence) -> bool {
    // Do not manufacture history from an unrefreshed legacy row.
    (current.occupancy_recorded || !current.attached)
        && previous.is_none_or(|old| !old.same_evidence(current, presence))
}

async fn stamp(
    db: &mut Transaction<'_>,
    keys: &[SlotKey<'_>],
    observed_at: DateTime<Utc>,
) -> sqlx::Result<()> {
    let Transaction::Postgres(pg) = db else {
        return stamp_sqlite(db, keys, observed_at).await;
    };
    // Zip the composite slot keys with PostgreSQL's multi-array unnest and stamp them atomically.
    // ast-grep-ignore: owner-handwritten-query
    sqlx::query(
        "update printer_positions p set occupancy_at = $4
         from unnest($1::uuid[], $2::text[], $3::int[]) as saved(printer, holder, slot)
         where (p.printer_id, p.holder, p.position) = (saved.printer, saved.holder, saved.slot)",
    )
    .bind(keys.iter().map(|key| key.0).collect::<Vec<_>>())
    .bind(keys.iter().map(|key| key.1).collect::<Vec<_>>())
    .bind(keys.iter().map(|key| key.2).collect::<Vec<_>>())
    .bind(observed_at)
    .execute(&mut **pg)
    .await?;
    Ok(())
}

async fn stamp_sqlite(
    db: &mut Transaction<'_>,
    keys: &[SlotKey<'_>],
    observed_at: DateTime<Utc>,
) -> sqlx::Result<()> {
    let saved =
        |path: &'static str| Expr::cust_with_expr("json_extract(\"value\", ?)", Expr::val(path));
    let slots = Query::select()
        .expr(Func::cust("unhex").args([saved("$[0]"), Expr::val("-")]))
        .expr(saved("$[1]"))
        .expr(saved("$[2]"))
        .from_function(Func::cust("json_each").arg(json(keys)?), "saved")
        .take();
    let stamp = Query::update()
        .table(POSITIONS)
        .value("occupancy_at", observed_at)
        .and_where(
            Expr::tuple(["printer_id", "holder", "position"].map(Expr::col)).in_subquery(slots),
        )
        .take();
    query_tx!(db, stamp, query_with, execute).map(drop)
}

/// Only for the session that just accepted the report. A new observation in
/// the same unchanged position inherits the exact existing occupancy fact
/// time, not the time of a percentage-only update or an arbitrary current
/// slot lookup from a past job.
pub(in crate::printers) async fn accepted_stamps(
    db: Read<'_, '_>,
    printer: Uuid,
) -> sqlx::Result<OccupancyStamps> {
    let stamps = Query::select()
        .columns(["holder", "unit_serial", "position", "occupancy_at"])
        .from(POSITIONS)
        .and_where(Expr::col("printer_id").eq(printer))
        .and_where(Expr::col("attached"))
        .and_where(Expr::col("loaded"))
        .and_where(Expr::col("occupancy_at").is_not_null())
        .and_where(
            Expr::col("unreported")
                .or(Expr::col("report_lost"))
                .or(Expr::col("ambiguous_holder"))
                .or(Expr::col("ambiguous_tag"))
                .not(),
        )
        .and_where(is_distinct_from(
            Expr::col("note"),
            "may_be_on_external_holder",
        ))
        .take();
    let rows: Vec<(String, Option<String>, i32, DateTime<Utc>)> =
        query_read!(db, stamps, query_as_with, fetch_all)?;
    Ok(rows
        .into_iter()
        .map(|(holder, serial, slot, at)| ((holder, serial, slot), at))
        .collect())
}

fn occupancy(location: Location, observed_at: DateTime<Utc>, presence: Presence) -> Fact {
    Fact::Occupancy {
        id: Uuid::new_v4(),
        location,
        observed_at,
        presence,
    }
}
