mod preparation;

use std::time::Duration;

use prism3d_contracts::host::production_access_v1::RecordedSubmitter;
use sea_query::{
    Asterisk, Expr, ExprTrait, Func, FunctionCall, JoinType, Order, PostgresQueryBuilder, Query,
    SelectStatement, extension::postgres::PgFunc,
};
use sea_query_sqlx::SqlxBinder;
use serde::Serialize;
use sqlx::postgres::PgPoolOptions;
use sqlx::{AssertSqlSafe, PgPool};
use uuid::Uuid;

pub use preparation::{PreparationError, RequestInputRecovery};

/// A Production-only Postgres store.
#[derive(Clone)]
pub struct Store(PgPool);

/// Failure to open the configured owner database.
#[derive(Debug, thiserror::Error)]
pub enum StartError {
    #[error("could not connect to the Production database")]
    Connect(#[source] sqlx::Error),
    #[error("could not check the Production database boundary")]
    Inspect(#[source] sqlx::Error),
    #[error("the configured Production database contains other owners' tables")]
    NotDedicated,
    #[error("could not migrate the Production database")]
    Migrate(#[source] sqlx::migrate::MigrateError),
}

impl Store {
    /// Open and migrate the Production database. Never pass a workshop or
    /// Projects database here.
    ///
    /// # Errors
    /// Returns a connection or migration error; never falls back to another owner.
    pub async fn connect(url: &str) -> Result<Self, StartError> {
        let pool = PgPoolOptions::new()
            .acquire_timeout(Duration::from_secs(5))
            .connect(url)
            .await
            .map_err(StartError::Connect)?;
        if contains_foreign_relations(&pool)
            .await
            .map_err(StartError::Inspect)?
        {
            return Err(StartError::NotDedicated);
        }
        sqlx::migrate!()
            .run(&pool)
            .await
            .map_err(StartError::Migrate)?;
        Ok(Self(pool))
    }

    /// PostgreSQL's lateral aggregate counts reservations and returns sorted active
    /// printer UUIDs (or an empty UUID array) in the same statement as the page.
    pub(super) async fn page(
        &self,
        after: i64,
    ) -> Result<impl Iterator<Item = (RecordedSubmitter, Entry)> + use<>, sqlx::Error> {
        let copies = Expr::col(("r", "copies"));
        let (sql, args) = Query::select()
            .columns([
                ("r", "position"),
                ("r", "submission_id"),
                ("r", "id"),
                ("r", "plate_number"),
                ("r", "priority"),
                ("r", "assigned_printer"),
                ("s", "submitter"),
                ("s", "grant_revision"),
            ])
            .expr_as(copies.clone(), "requested")
            .columns([
                ("j", "claimed"),
                ("j", "claimed_printers"),
                ("j", "completed"),
                ("j", "failed"),
                ("j", "cancelled"),
                ("j", "rejected"),
            ])
            .expr_as(
                copies.clone().sub(Expr::col(("j", "completed"))),
                "remaining",
            )
            .expr_as(copies.sub(Expr::col(("j", "originals"))), "unclaimed")
            .expr_as(
                Expr::col(("j", "originals"))
                    .sub(Expr::col(("j", "completed")))
                    .sub(Expr::col(("j", "claimed"))),
                "needs_replacement",
            )
            .from_as("plate_requests", "r")
            .join_as(
                JoinType::InnerJoin,
                "submissions",
                "s",
                Expr::col(("s", "id")).equals(("r", "submission_id")),
            )
            // SeaQuery emits an ON clause for a lateral join; ON TRUE is a cross join.
            .join_lateral(
                JoinType::InnerJoin,
                reservation_counts(),
                "j",
                Expr::Constant(true.into()),
            )
            .and_where(Expr::col(("r", "position")).gt(after))
            .order_by(("r", "position"), Order::Asc)
            .limit(50)
            .build_sqlx(PostgresQueryBuilder);
        let rows: Vec<PageRow> = sqlx::query_as_with(AssertSqlSafe(sql), args)
            .fetch_all(&self.0)
            .await?;
        Ok(rows.into_iter().map(|row| {
            (
                RecordedSubmitter {
                    profile: row.submitter.into(),
                    revision: row.grant_revision.into(),
                },
                row.entry,
            )
        }))
    }
}

fn reservation_counts() -> SelectStatement {
    let active = Expr::col("outcome").is_null();
    Query::select()
        .expr_as(
            Func::count(Expr::col(Asterisk)).filter(Expr::col("replaces").is_null()),
            "originals",
        )
        .expr_as(
            Func::count(Expr::col(Asterisk)).filter(active.clone()),
            "claimed",
        )
        .expr_as(claimed_printer_array(active), "claimed_printers")
        .expr_as(count_outcome("failed"), "failed")
        .expr_as(count_outcome("cancelled"), "cancelled")
        .expr_as(count_outcome("rejected"), "rejected")
        .expr_as(count_outcome("accepted"), "completed")
        .from("reservations")
        .and_where(Expr::col("request_id").equals(("r", "id")))
        .take()
}

fn count_outcome(outcome: &'static str) -> FunctionCall {
    Func::count(Expr::col(Asterisk))
        .filter(Expr::col("outcome").eq(Expr::val(outcome).as_enum("plate_outcome")))
}

fn claimed_printer_array(active: Expr) -> FunctionCall {
    // SeaQuery has no ORDER BY argument for ARRAY_AGG. Keep the static marker
    // while the bundled revocation fixture identifies this read in pg_stat_activity.
    let ordered = Expr::cust_with_expr(
        "$1 ORDER BY $1 /* from plate_requests r */",
        Expr::col("printer_id"),
    );
    Func::coalesce([
        PgFunc::array_agg(ordered).filter(active).into(),
        Expr::val("{}").as_enum("uuid[]"),
    ])
}

/// PostgreSQL's catalog exposes relation kinds and schemas that the owner guard
/// needs to inspect before SQLx touches the migration history.
async fn contains_foreign_relations(pool: &PgPool) -> sqlx::Result<bool> {
    // ast-grep-ignore: owner-handwritten-query
    sqlx::query_scalar(
        "select exists (
            select from pg_catalog.pg_class c
            join pg_catalog.pg_namespace n on c.relnamespace=n.oid
            where n.nspname not in ('pg_catalog','information_schema')
              and n.nspname not like 'pg!_%' escape '!'
              and c.relkind in ('r','p','f','m','v')
              and not (n.nspname='public' and c.relname in
                ('_sqlx_migrations','submissions','plate_requests','reservations',
                 'request_input_preparations'))
        )",
    )
    .fetch_one(pool)
    .await
}

#[derive(sqlx::FromRow)]
struct PageRow {
    submitter: Uuid,
    grant_revision: Uuid,
    #[sqlx(flatten)]
    entry: Entry,
}

/// The existing public queue projection. No submitter, input or grant is
/// included, and the identifiers confer no access to Projects.
#[derive(Serialize, sqlx::FromRow)]
pub struct Entry {
    position: i64,
    submission_id: Uuid,
    id: Uuid,
    plate_number: Option<i64>,
    priority: i32,
    assigned_printer: Option<Uuid>,
    #[sqlx(skip)]
    pub(super) access_hold: bool,
    requested: i32,
    claimed: i64,
    claimed_printers: Vec<Uuid>,
    completed: i64,
    failed: i64,
    cancelled: i64,
    rejected: i64,
    remaining: i64,
    unclaimed: i64,
    needs_replacement: i64,
}
