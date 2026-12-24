use std::collections::BTreeSet;

use chrono::{DateTime, Utc};
use sea_query::{
    Asterisk, CaseStatement, Expr, ExprTrait, Func, JoinType, OnConflict, Order, Query,
    SelectStatement, UnionType,
};
use serde::Deserialize;
use serde_json::Value;
use sqlx::types::Json;
use uuid::Uuid;

use super::SpoolPrint;
use crate::Mode;
use crate::database::{Engine, Transaction, query_tx};

/// How many prints the spool page lists.
const SHOWN: u64 = 4;

/// PostgreSQL decodes the JSON batch using the display row's native types in one upsert.
pub(super) async fn save_summaries(tx: &mut Transaction<'_>, jobs: Vec<Value>) -> sqlx::Result<()> {
    let Transaction::Postgres(pg) = tx else {
        return save_sqlite_summaries(tx, jobs).await;
    };
    // ast-grep-ignore: owner-handwritten-query
    sqlx::query(
        "insert into filament_job_display
         select * from jsonb_populate_recordset(null::filament_job_display, $1)
         on conflict (id) do update set name = excluded.name, printer = excluded.printer,
             started_at = excluded.started_at, ended_at = excluded.ended_at,
             state = excluded.state, progress = excluded.progress",
    )
    .bind(Json(jobs))
    .execute(&mut **pg)
    .await?;
    Ok(())
}

#[derive(Deserialize)]
struct Summary {
    id: Uuid,
    name: Option<String>,
    printer: Option<String>,
    started_at: DateTime<Utc>,
    ended_at: Option<DateTime<Utc>>,
    state: String,
    progress: Option<f64>,
}

async fn save_sqlite_summaries(tx: &mut Transaction<'_>, jobs: Vec<Value>) -> sqlx::Result<()> {
    const FIELDS: [&str; 6] = [
        "name",
        "printer",
        "started_at",
        "ended_at",
        "state",
        "progress",
    ];
    // Bound the number of bind parameters without splitting the owner transaction.
    const JOBS_PER_WRITE: usize = 128;
    for batch in jobs.chunks(JOBS_PER_WRITE) {
        let mut statement = Query::insert();
        statement
            .into_table("filament_job_display")
            .columns(["id"].into_iter().chain(FIELDS))
            .on_conflict(OnConflict::column("id").update_columns(FIELDS).to_owned());
        for job in batch {
            let job =
                Summary::deserialize(job).map_err(|error| sqlx::Error::Encode(Box::new(error)))?;
            statement
                .values([
                    Expr::val(job.id),
                    Expr::val(job.name),
                    Expr::val(job.printer),
                    Expr::val(job.started_at),
                    Expr::val(job.ended_at),
                    Expr::val(job.state),
                    Expr::val(job.progress),
                ])
                .expect("a job summary specifies one value for each column");
        }
        query_tx!(tx, statement, query_with, execute)?;
    }
    Ok(())
}

pub(super) async fn recent(
    tx: &mut Transaction<'_>,
    spools: &[Uuid],
    mode: Mode,
) -> sqlx::Result<Vec<SpoolPrint>> {
    if tx.engine() == Engine::Sqlite {
        return recent_sqlite(tx, spools, mode).await;
    }
    let requested = Query::select()
        .distinct()
        .expr_as(Func::cust("unnest").arg(spools.to_vec()), "id")
        .take();
    // Keep both limits per spool, and don't reference bundled tables in standalone modes.
    let newest = newest(mode, Expr::col(("requested", "id")), Engine::Postgres);
    let statement = Query::select()
        .expr_as(Expr::col(("requested", "id")), "spool_id")
        .column(("p", Asterisk))
        .from_subquery(requested, "requested")
        .join_lateral(JoinType::InnerJoin, newest, "p", Expr::val(true))
        .order_by(("requested", "id"), Order::Asc)
        .order_by(("p", "at"), Order::Desc)
        .order_by(("p", "job_id"), Order::Asc)
        .take();
    query_tx!(tx, statement, query_as_with, fetch_all)
}

async fn recent_sqlite(
    tx: &mut Transaction<'_>,
    spools: &[Uuid],
    mode: Mode,
) -> sqlx::Result<Vec<SpoolPrint>> {
    // SQLite has no lateral join; keep the bounded per-spool query on this same snapshot.
    let mut rows = Vec::new();
    for &spool in spools.iter().collect::<BTreeSet<_>>() {
        let statement = Query::select()
            .expr_as(Expr::val(spool), "spool_id")
            .column(Asterisk)
            .from_subquery(newest(mode, Expr::val(spool), Engine::Sqlite), "p")
            .order_by("at", Order::Desc)
            .order_by("job_id", Order::Asc)
            .take();
        let prints: Vec<SpoolPrint> = query_tx!(tx, statement, query_as_with, fetch_all)?;
        rows.extend(prints);
    }
    Ok(rows)
}

fn newest(mode: Mode, spool: Expr, engine: Engine) -> SelectStatement {
    let client = client_prints(spool.clone(), engine);
    let prints = match mode {
        Mode::Standalone | Mode::HomeAssistant => client,
        Mode::Bundled => {
            let client = match engine {
                Engine::Postgres => client,
                // The limits on the UNION's inputs belong inside subqueries in SQLite.
                Engine::Sqlite => Query::select()
                    .column(Asterisk)
                    .from_subquery(client, "client")
                    .take(),
            };
            Query::select()
                .column(Asterisk)
                .from_subquery(machine_prints(spool, engine), "machine_prints")
                .union(UnionType::All, client)
                .take()
        }
    };
    Query::select()
        .column(Asterisk)
        .from_subquery(prints, "prints")
        .order_by("at", Order::Desc)
        .order_by("job_id", Order::Asc)
        .limit(SHOWN)
        .take()
}

fn real_type(engine: Engine) -> &'static str {
    match engine {
        Engine::Postgres => "float8",
        Engine::Sqlite => "real",
    }
}

fn client_prints(spool: Expr, engine: Engine) -> SelectStatement {
    let outcome = Expr::col("outcome");
    let state = CaseStatement::new()
        .case(outcome.clone().eq("cancelled"), "stopped")
        .finally(Func::coalesce([outcome, Expr::val("ended")]));
    Query::select()
        .expr_as(Expr::col("id"), "job_id")
        .columns(["name", "printer"])
        .expr_as(Expr::col("updated_at"), "at")
        .expr_as(state, "state")
        .expr_as(Func::cast_as(Expr::null(), real_type(engine)), "progress")
        .expr_as(
            Func::cast_as(Expr::col("grams"), real_type(engine)),
            "grams",
        )
        .from("client_prints")
        .and_where(Expr::col("spool_id").eq(spool))
        .order_by("updated_at", Order::Desc)
        .order_by("id", Order::Asc)
        .limit(SHOWN)
        .take()
}

fn machine_prints(spool: Expr, engine: Engine) -> SelectStatement {
    let at = Func::coalesce([
        Expr::col(("j", "ended_at")),
        Expr::col(("j", "started_at")),
        Func::min(Expr::col(("sp", "usage_at"))).into(),
        Func::min(Expr::col(("sp", "created_at"))).into(),
    ]);
    let settled = Expr::col(("sp", "settled"));
    let all_settled = match engine {
        Engine::Postgres => Func::cust("bool_and").arg(settled),
        Engine::Sqlite => Func::min(settled),
    };
    let missing_state = CaseStatement::new()
        .case(Expr::from(all_settled), "ended")
        .finally("printing");
    let state = Func::coalesce([Expr::col(("j", "state")), missing_state.into()]);
    Query::select()
        .column(("sp", "job_id"))
        .columns([("j", "name"), ("j", "printer")])
        .expr_as(at, "at")
        .expr_as(state, "state")
        .column(("j", "progress"))
        .expr_as(
            Func::cast_as(Func::sum(Expr::col(("sp", "grams"))), real_type(engine)),
            "grams",
        )
        .from_as("spool_prints", "sp")
        .join_as(
            JoinType::LeftJoin,
            "filament_job_display",
            "j",
            Expr::col(("j", "id")).equals(("sp", "job_id")),
        )
        .and_where(Expr::col(("sp", "spool_id")).eq(spool))
        .group_by_columns([("sp", "job_id"), ("j", "id")])
        .order_by("at", Order::Desc)
        .order_by(("sp", "job_id"), Order::Asc)
        .limit(SHOWN)
        .take()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::database::Pool;
    use serde_json::json;

    #[tokio::test]
    async fn sqlite_limits_recent_prints_per_spool_in_microsecond_order() {
        let sqlite = sqlx::SqlitePool::connect("sqlite::memory:").await.unwrap();
        sqlx::migrate!("./migrations/sqlite")
            .run(&sqlite)
            .await
            .unwrap();
        let first = Uuid::from_u128(1);
        let second = Uuid::from_u128(2);
        sqlx::query(
            "insert into spools (id, code, starting_weight_grams, remaining_weight_grams, bought_as)
             values (?1, 'AAAAA', 750, 500, 'spool'), (?2, 'BBBBB', 750, 500, 'spool')",
        )
        .bind(first)
        .bind(second)
        .execute(&sqlite)
        .await
        .unwrap();
        let jobs = [
            (10, first, "2025-05-12T01:02:03.000005Z"),
            (11, first, "2025-05-12T01:02:03.000000Z"),
            (12, first, "2025-05-12T01:02:03.000004Z"),
            (13, first, "2025-05-12T01:02:03.000003Z"),
            (14, first, "2025-05-12T01:02:03.000001Z"),
            (15, second, "2025-05-12T01:02:03.000002Z"),
        ];
        for (job, spool, _) in jobs {
            sqlx::query(
                "insert into spool_prints (job_id, holder, position, spool_id)
                 values (?1, 'external', 1, ?2)",
            )
            .bind(Uuid::from_u128(job))
            .bind(spool)
            .execute(&sqlite)
            .await
            .unwrap();
        }
        let pool = Pool::Sqlite(sqlite);
        let mut tx = pool.begin().await.unwrap();
        let summaries = jobs
            .into_iter()
            .map(|(job, _, at)| json!({"id": Uuid::from_u128(job), "started_at": at, "state": "finished"}))
            .collect();
        save_summaries(&mut tx, summaries).await.unwrap();
        let actual: Vec<_> = recent(&mut tx, &[second, first, first], Mode::Bundled)
            .await
            .unwrap()
            .into_iter()
            .map(|row| (row.spool_id, row.print.job_id))
            .collect();
        assert_eq!(
            actual,
            [
                (first, 10),
                (first, 12),
                (first, 13),
                (first, 14),
                (second, 15)
            ]
            .map(|(spool, job)| (spool, Uuid::from_u128(job))),
        );
    }
}
