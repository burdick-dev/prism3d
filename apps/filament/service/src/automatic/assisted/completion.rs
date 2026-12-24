use crate::database::{Engine, Transaction, query_tx};
use sea_query::{CommonTableExpression, Expr, ExprTrait, Func, Query};
use uuid::Uuid;

use super::super::{Span, Time, history};

pub(super) async fn complete(
    db: &mut Transaction<'_>,
    place: Uuid,
    id: Uuid,
    end: Time,
    detected: bool,
) -> sqlx::Result<()> {
    let spans = take_spans(db, id, end).await?;
    save_finish(db, id, end, detected, spans.is_empty()).await?;
    history::replace(db, id, place, &spans).await
}

async fn save_finish(
    db: &mut Transaction<'_>,
    id: Uuid,
    end: Time,
    detected: bool,
    unassigned: bool,
) -> sqlx::Result<()> {
    let samples = Query::delete()
        .from_table("assisted_temperatures")
        .and_where(Expr::col("session_id").eq(id))
        .take();
    let mut update = Query::update();
    let mut peak = Query::select();
    let engine = db.engine();
    match engine {
        Engine::Postgres => {
            let mut samples = samples.clone();
            samples.returning(Query::returning().columns(["celsius", "observed_at"]));
            update.with_cte(
                CommonTableExpression::new()
                    .table_name("samples")
                    .query(samples)
                    .to_owned(),
            );
            peak.from("samples");
        }
        Engine::Sqlite => {
            // BEGIN IMMEDIATE excludes new temperature samples until after the
            // session is finished and its samples have been deleted.
            peak.from("assisted_temperatures")
                .and_where(Expr::col("session_id").eq(id));
        }
    }
    peak.expr(Func::max(Expr::col("celsius")))
        .and_where(Expr::col("observed_at").lte(end));
    update
        .table("dryer_sessions")
        .value("active", false)
        .value("revision", Uuid::new_v4())
        .value("ended_at", end)
        .value("detected_end", detected.then_some(end))
        .value("peak_temperature_celsius", peak)
        .value("reason", unassigned.then_some("unassigned"))
        .and_where(Expr::col("id").eq(id));
    query_tx!(db, update, query_with, execute)?;
    if engine == Engine::Sqlite {
        query_tx!(db, samples, query_with, execute)?;
    }
    Ok(())
}

async fn take_spans(db: &mut Transaction<'_>, id: Uuid, end: Time) -> sqlx::Result<Vec<Span>> {
    let visits: Vec<(Uuid, Time, Option<Time>)> = query_tx!(
        db,
        Query::delete()
            .from_table("assisted_visits")
            .and_where(Expr::col("session_id").eq(id))
            .returning(Query::returning().columns(["spool_id", "arrived_at", "left_at"])),
        query_as_with,
        fetch_all
    )?;
    Ok(visits
        .into_iter()
        .filter_map(|(spool_id, started_at, left_at)| {
            let ended_at = left_at.map_or(end, |left| std::cmp::min(left, end));
            (started_at < ended_at).then_some(Span {
                spool_id,
                started_at,
                ended_at,
            })
        })
        .collect())
}
