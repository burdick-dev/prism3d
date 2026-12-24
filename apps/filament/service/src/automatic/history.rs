//! Each stay in a dryer is one run on that spool's history, even if it left and came back.

use crate::database::{Engine, Transaction, query_tx};
use sea_query::{
    Asterisk, CommonTableExpression, Expr, ExprTrait, Func, JoinType, Query, WithClause,
};
use uuid::Uuid;

use super::Span;

/// Rebuild the history in the same transaction that completes or corrects the session.
/// Deleting an entry also deletes its spool link. An empty session has no entries.
pub(super) async fn replace(
    db: &mut Transaction<'_>,
    session: Uuid,
    place: Uuid,
    spans: &[Span],
) -> sqlx::Result<()> {
    query_tx!(
        db,
        Query::delete()
            .from_table("drying_entries")
            .and_where(Expr::col("automatic_session_id").eq(session)),
        query_with,
        execute
    )?;

    match db.engine() {
        Engine::Postgres => replace_postgres(db, session, place, spans).await,
        Engine::Sqlite => replace_sqlite(db, session, place, spans).await,
    }
}

async fn replace_postgres(
    db: &mut Transaction<'_>,
    session: Uuid,
    place: Uuid,
    spans: &[Span],
) -> sqlx::Result<()> {
    let links = Query::select()
        .columns([("added", "id"), ("stays", "spool_id")])
        .from("added")
        .join(
            JoinType::InnerJoin,
            "stays",
            Expr::col(("stays", "id")).equals(("added", "id")),
        )
        .take();
    query_tx!(
        db,
        Query::insert()
            .with_cte(
                WithClause::new()
                    .cte(stays(spans))
                    .cte(added(session, place))
                    .to_owned(),
            )
            .into_table("drying_entry_spools")
            .columns(["drying_entry_id", "spool_id"])
            .select_from(links)
            .expect("the entry and spool selections match the link columns"),
        query_with,
        execute
    )?;
    Ok(())
}

async fn replace_sqlite(
    db: &mut Transaction<'_>,
    session: Uuid,
    place: Uuid,
    spans: &[Span],
) -> sqlx::Result<()> {
    // SQLite cannot put INSERT … RETURNING in a CTE. Bind the same id to
    // the entry and its link, with both writes in the caller's transaction.
    for span in spans {
        let id = Uuid::new_v4();
        query_tx!(
            db,
            Query::insert()
                .into_table("drying_entries")
                .columns([
                    "id",
                    "automatic_session_id",
                    "place_id",
                    "started_at",
                    "automatic_end",
                    "duration_seconds"
                ])
                .values_panic([
                    id.into(),
                    session.into(),
                    place.into(),
                    span.started_at.into(),
                    span.ended_at.into(),
                    elapsed_seconds(span).into(),
                ]),
            query_with,
            execute
        )?;
        query_tx!(
            db,
            Query::insert()
                .into_table("drying_entry_spools")
                .columns(["drying_entry_id", "spool_id"])
                .values_panic([id.into(), span.spool_id.into()]),
            query_with,
            execute
        )?;
    }
    Ok(())
}

fn elapsed_seconds(span: &Span) -> i64 {
    // Match PostgreSQL's nearest-second rounding on stored microseconds, not
    // SQLite's millisecond-resolution date arithmetic.
    const MICROS_PER_SECOND: i64 = 1_000_000;
    let seconds = span.ended_at.timestamp() - span.started_at.timestamp();
    let fractional_micros = i64::from(span.ended_at.timestamp_subsec_micros())
        - i64::from(span.started_at.timestamp_subsec_micros());
    std::cmp::max(
        seconds + (fractional_micros + MICROS_PER_SECOND / 2).div_euclid(MICROS_PER_SECOND),
        1,
    )
}

fn stays(spans: &[Span]) -> CommonTableExpression {
    let rows = Func::cust("unnest").args([
        Expr::val(spans.iter().map(|s| s.spool_id).collect::<Vec<_>>()).cast_as("uuid[]"),
        Expr::val(spans.iter().map(|s| s.started_at).collect::<Vec<_>>()).cast_as("timestamptz[]"),
        Expr::val(spans.iter().map(|s| s.ended_at).collect::<Vec<_>>()).cast_as("timestamptz[]"),
    ]);
    // Give each span its own id before inserting, so the links don't depend on row order.
    let select = Query::select()
        .expr(Func::cust("gen_random_uuid"))
        .column(Asterisk)
        .from_function(rows, "span")
        .take();
    CommonTableExpression::new()
        .table_name("stays")
        .columns(["id", "spool_id", "started_at", "ended_at"])
        .query(select)
        .to_owned()
}

fn added(session: Uuid, place: Uuid) -> CommonTableExpression {
    let elapsed = Expr::cust_with_expr(
        "EXTRACT(EPOCH FROM $1)",
        Expr::col("ended_at").sub(Expr::col("started_at")),
    );
    let seconds =
        Expr::from(Func::greatest([1_i64.into(), Func::round(elapsed).into()])).cast_as("bigint");
    let entries = Query::select()
        .column("id")
        .expr(Expr::val(session))
        .expr(Expr::val(place))
        .columns(["started_at", "ended_at"])
        .expr(seconds)
        .from("stays")
        .take();
    let insert = Query::insert()
        .into_table("drying_entries")
        .columns([
            "id",
            "automatic_session_id",
            "place_id",
            "started_at",
            "automatic_end",
            "duration_seconds",
        ])
        .select_from(entries)
        .expect("the stay selections match the drying entry columns")
        .returning_col("id")
        .take();
    CommonTableExpression::new()
        .table_name("added")
        .query(insert)
        .to_owned()
}
