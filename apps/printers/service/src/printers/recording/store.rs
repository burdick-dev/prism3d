use sea_query::{Expr, ExprTrait, PostgresQueryBuilder, Query};
use sea_query_sqlx::SqlxBinder;
use sqlx::{AssertSqlSafe, PgConnection, PgPool};

use super::{Policy, Threshold};
use crate::postgres::uuid;

pub(super) async fn read(pool: &PgPool) -> sqlx::Result<Policy> {
    let (sql, args) = Query::select()
        .columns(["threshold", "revision"])
        .from("print_recording_policy")
        .and_where(Expr::col("singleton"))
        .build_sqlx(PostgresQueryBuilder);
    sqlx::query_as_with(AssertSqlSafe(sql), args)
        .fetch_one(pool)
        .await
}

pub(super) async fn save(db: &mut PgConnection, policy: Policy) -> sqlx::Result<Option<Policy>> {
    let threshold = match policy.threshold {
        Threshold::Acceptance => "acceptance",
        Threshold::FirstFlow => "first_flow",
        Threshold::Completion => "completion",
    };
    let (sql, args) = Query::update()
        .table("print_recording_policy")
        .value(
            "threshold",
            super::super::job_records::print_threshold(threshold),
        )
        .value("revision", uuid())
        .and_where(Expr::col("singleton"))
        .and_where(Expr::col("revision").eq(policy.revision))
        .returning(Query::returning().columns(["threshold", "revision"]))
        .build_sqlx(PostgresQueryBuilder);
    sqlx::query_as_with(AssertSqlSafe(sql), args)
        .fetch_optional(db)
        .await
}
