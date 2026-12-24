//! Retain occupancy transitions and their exact timestamps independently of
//! display refreshes (notes, model text and percent).

use std::collections::BTreeMap;

use chrono::{DateTime, Utc};
use sea_query::{
    Asterisk, CommonTableExpression, Expr, ExprTrait, Func, JoinType, PostgresQueryBuilder, Query,
    TableRef,
};
use sea_query_sqlx::SqlxBinder;
use sqlx::{AssertSqlSafe, PgConnection, PgExecutor, PgPool};
use uuid::Uuid;

use crate::{postgres::is_distinct_from, printers::usage::OccupancyStamps};

use super::feed::{Fact, Location, Presence, append};
use super::positions::{SlotRow, slot_rows};

const POSITIONS: &str = "printer_positions";

pub(in crate::printers) async fn has_ambiguous_positions(
    pool: &PgPool,
    printer: Uuid,
) -> sqlx::Result<bool> {
    let ambiguous = Query::select()
        .expr(Expr::val(true))
        .from(POSITIONS)
        .and_where(Expr::col("printer_id").eq(printer))
        .and_where(Expr::col("attached"))
        .and_where(Expr::col("ambiguous_tag").or(Expr::col("ambiguous_holder")))
        .to_owned();
    let (sql, args) = Query::select()
        .expr(Expr::exists(ambiguous))
        .build_sqlx(PostgresQueryBuilder);
    sqlx::query_scalar_with(AssertSqlSafe(sql), args)
        .fetch_one(pool)
        .await
}

/// A simultaneous tag or mount is not evidence of movement. Clear suppression only
/// on a fresh report of the position itself, not when another machine's report changes.
pub(in crate::printers) async fn suppress_ambiguity(
    db: &mut PgConnection,
    printer: Uuid,
) -> sqlx::Result<bool> {
    let with = Query::with()
        .cte(duplicate_tags())
        .cte(duplicate_mounts())
        .cte(ambiguity_flags(printer))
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
    let (sql, args) = Query::update()
        .table(TableRef::from(POSITIONS).alias("p"))
        .from("flags")
        .value("ambiguous_tag", Expr::col(("flags", "ambiguous_tag")))
        .value("ambiguous_holder", Expr::col(("flags", "ambiguous_holder")))
        .and_where(key("p").eq(key("flags")))
        .and_where(is_distinct_from(flags("p"), flags("flags")))
        .with_cte(with)
        .build_sqlx(PostgresQueryBuilder);
    let done = sqlx::query_with(AssertSqlSafe(sql), args)
        .execute(db)
        .await?;
    Ok(done.rows_affected() > 0)
}

fn duplicate_tags() -> CommonTableExpression {
    let tag = normalized_tag(Expr::col("tag"));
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
    // Count distinct mounts, not all the slots on one mount. PostgreSQL counts composite keys.
    let mount = Expr::tuple([Expr::col("printer_id"), Expr::col("holder")]);
    let query = Query::select()
        .column("unit_serial")
        .from(POSITIONS)
        .and_where(Expr::col("attached"))
        .and_where(Expr::col("report_lost").not())
        .and_where(Expr::col("unit_serial").is_not_null())
        .group_by_col("unit_serial")
        .and_having(Expr::from(Func::count_distinct(mount)).gt(1_i64))
        .to_owned();
    CommonTableExpression::new()
        .table_name("units")
        .query(query)
        .to_owned()
}

fn ambiguity_flags(printer: Uuid) -> CommonTableExpression {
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
                .and(normalized_tag(p("tag")).eq(tag))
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

fn normalized_tag(tag: Expr) -> Expr {
    Func::upper(Func::cust("btrim").arg(tag)).into()
}

pub(in crate::printers) async fn record_occupancy(
    db: &mut PgConnection,
    before: &[SlotRow],
    observed_at: DateTime<Utc>,
) -> sqlx::Result<bool> {
    let after = slot_rows(db, None).await?;
    publish_occupancy(db, before, after, observed_at).await
}

pub(in crate::printers) async fn publish_occupancy(
    db: &mut PgConnection,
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
    db: &mut PgConnection,
    keys: &[SlotKey<'_>],
    observed_at: DateTime<Utc>,
) -> sqlx::Result<()> {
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
    .execute(db)
    .await?;
    Ok(())
}

/// Only for the session that just accepted the report. A new observation in
/// the same unchanged position inherits the exact existing occupancy fact
/// time, not the time of a percentage-only update or an arbitrary current
/// slot lookup from a past job.
pub(in crate::printers) async fn accepted_stamps<'a>(
    db: impl PgExecutor<'a>,
    printer: Uuid,
) -> sqlx::Result<OccupancyStamps> {
    let (sql, args) = Query::select()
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
        .build_sqlx(PostgresQueryBuilder);
    let rows: Vec<(String, Option<String>, i32, DateTime<Utc>)> =
        sqlx::query_as_with(AssertSqlSafe(sql), args)
            .fetch_all(db)
            .await?;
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
