use prism3d_contracts::host::production_access_v1::RecordedSubmitter;
use sea_query::{
    Expr, ExprTrait, Func, FunctionCall, JoinType, Order, PostgresQueryBuilder, Query,
    SelectStatement, SqliteQueryBuilder, extension::postgres::PgFunc,
};
use sea_query_sqlx::SqlxBinder;
use serde::Serialize;
use sqlx::{AssertSqlSafe, types::Json};
use uuid::Uuid;

use super::{Pool, Store};

const PLATE_COLUMNS: [&str; 7] = [
    "position",
    "submission_id",
    "id",
    "plate_number",
    "priority",
    "assigned_printer",
    "copies",
];
const SUBMITTER_COLUMNS: [&str; 2] = ["submitter", "grant_revision"];
const PAGE_LIMIT: u64 = 50;

impl Store {
    pub(crate) async fn page(
        &self,
        after: i64,
    ) -> Result<Vec<(RecordedSubmitter, Entry)>, sqlx::Error> {
        match &self.0 {
            Pool::Postgres(pool) => {
                let (sql, args) =
                    queue_page(after, postgres_printers()).build_sqlx(PostgresQueryBuilder);
                let rows: Vec<PageRow<Vec<Uuid>>> = sqlx::query_as_with(AssertSqlSafe(sql), args)
                    .fetch_all(pool)
                    .await?;
                Ok(rows
                    .into_iter()
                    .map(|row| row.into_entry(|ids| ids))
                    .collect())
            }
            Pool::Sqlite(pool) => {
                let (sql, args) =
                    queue_page(after, sqlite_printers()).build_sqlx(SqliteQueryBuilder);
                let rows: Vec<PageRow<Json<Vec<Uuid>>>> =
                    sqlx::query_as_with(AssertSqlSafe(sql), args)
                        .fetch_all(pool)
                        .await?;
                Ok(rows
                    .into_iter()
                    .map(|row| row.into_entry(|ids| ids.0))
                    .collect())
            }
        }
    }
}

fn queue_page(after: i64, printers: impl Into<Expr>) -> SelectStatement {
    let columns = PLATE_COLUMNS
        .into_iter()
        .chain(SUBMITTER_COLUMNS)
        .map(|name| ("r", name));
    let copies = Expr::col(("r", "copies"));
    let originals = reservation_count(Expr::col(("j", "replaces")).is_null());
    let completed = count_outcome("accepted");
    let claimed = reservation_count(active());
    Query::select()
        .columns(columns.clone())
        .expr_as(copies.clone(), "requested")
        .expr_as(claimed.clone(), "claimed")
        .expr_as(printers, "claimed_printers")
        .expr_as(completed.clone(), "completed")
        .expr_as(count_outcome("failed"), "failed")
        .expr_as(count_outcome("cancelled"), "cancelled")
        .expr_as(count_outcome("rejected"), "rejected")
        .expr_as(copies.clone().sub(completed.clone()), "remaining")
        .expr_as(copies.sub(originals.clone()), "unclaimed")
        .expr_as(
            Expr::from(originals).sub(completed).sub(claimed),
            "needs_replacement",
        )
        .from_subquery(request_page(after), "r")
        .join_as(
            JoinType::LeftJoin,
            "reservations",
            "j",
            Expr::col(("j", "request_id")).equals(("r", "id")),
        )
        .group_by_columns(columns)
        .order_by(("r", "position"), Order::Asc)
        .take()
}

fn request_page(after: i64) -> SelectStatement {
    // Bound the requests before aggregating, and read their reservations in
    // the same statement so every projected count comes from one snapshot.
    Query::select()
        .columns(PLATE_COLUMNS.map(|name| ("r", name)))
        .columns(SUBMITTER_COLUMNS.map(|name| ("s", name)))
        .from_as("plate_requests", "r")
        .join_as(
            JoinType::InnerJoin,
            "submissions",
            "s",
            Expr::col(("s", "id")).equals(("r", "submission_id")),
        )
        .and_where(Expr::col(("r", "position")).gt(after))
        .order_by(("r", "position"), Order::Asc)
        .limit(PAGE_LIMIT)
        .take()
}

fn reservation_count(predicate: Expr) -> FunctionCall {
    // Count only real reservations; the left join also has an empty-row case.
    Func::count(Expr::col(("j", "id"))).filter(predicate)
}

fn count_outcome(outcome: &'static str) -> FunctionCall {
    // These internal literals resolve to the column type (PG enum or SQLite text).
    reservation_count(Expr::col(("j", "outcome")).eq(Expr::Constant(outcome.into())))
}

fn active() -> Expr {
    Expr::col(("j", "outcome")).is_null()
}

fn postgres_printers() -> FunctionCall {
    // SeaQuery has no ORDER BY argument for these aggregates.
    let printer = Expr::col(("j", "printer_id"));
    let ordered = Expr::cust_with_expr("$1 ORDER BY $1", printer.clone());
    Func::coalesce([
        PgFunc::array_agg(ordered)
            .filter(active().and(printer.is_not_null()))
            .into(),
        Expr::val("{}").as_enum("uuid[]"),
    ])
}

fn sqlite_printers() -> FunctionCall {
    let printer = Expr::col(("j", "printer_id"));
    // SQLite JSON cannot contain BLOBs. UUID hex decodes losslessly and the
    // order of the underlying BLOBs is the same as PostgreSQL's UUID order.
    Func::cust("json_group_array")
        .arg(Expr::cust_with_exprs(
            "hex(?) ORDER BY ?",
            [printer.clone(), printer.clone()],
        ))
        .filter(active().and(printer.is_not_null()))
}

#[derive(sqlx::FromRow)]
struct PageRow<Printers> {
    submitter: Uuid,
    grant_revision: Uuid,
    #[sqlx(flatten)]
    fields: Fields,
    claimed_printers: Printers,
}

impl<Printers> PageRow<Printers> {
    fn into_entry(
        self,
        printers: impl FnOnce(Printers) -> Vec<Uuid>,
    ) -> (RecordedSubmitter, Entry) {
        (
            RecordedSubmitter {
                profile: self.submitter.into(),
                revision: self.grant_revision.into(),
            },
            Entry {
                fields: self.fields,
                claimed_printers: printers(self.claimed_printers),
                access_hold: false,
            },
        )
    }
}

/// The public queue projection carries no submitter, input or grant.
#[derive(Serialize)]
pub struct Entry {
    #[serde(flatten)]
    fields: Fields,
    claimed_printers: Vec<Uuid>,
    pub(crate) access_hold: bool,
}

#[derive(Serialize, sqlx::FromRow)]
struct Fields {
    position: i64,
    submission_id: Uuid,
    id: Uuid,
    plate_number: Option<i64>,
    priority: i32,
    assigned_printer: Option<Uuid>,
    requested: i32,
    claimed: i64,
    completed: i64,
    failed: i64,
    cancelled: i64,
    rejected: i64,
    remaining: i64,
    unclaimed: i64,
    needs_replacement: i64,
}
