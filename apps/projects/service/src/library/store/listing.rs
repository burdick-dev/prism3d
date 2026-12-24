//! Shared read projection for the Library and import receipts.
use sea_query::{
    Asterisk, Expr, ExprTrait, Func, JoinType, Order, PostgresQueryBuilder, Query, SelectStatement,
};
use sea_query_sqlx::SqlxBinder;
use sqlx::{AssertSqlSafe, PgExecutor, PgPool};
use uuid::Uuid;

use super::Project;

fn library_selection(profile: Uuid) -> SelectStatement {
    let restored = Query::select()
        .expr(Expr::val(1))
        .from("project_snapshot_restores")
        .and_where(Expr::col("project_id").equals(("library", "id")))
        .take();
    let file_count = Query::select()
        .expr(Func::count(Expr::col(Asterisk)))
        .from("project_files")
        .and_where(Expr::col("project_id").equals(("library", "id")))
        .take();
    // Keep PostgreSQL's #>> semantics for a missing or JSON-null license claim.
    let license_url = Func::cust("jsonb_extract_path_text").args([
        Expr::col(("credit", "attribution")),
        Expr::val("user"),
        Expr::val("license_url"),
    ]);
    let listed_file = Expr::case(
        Expr::col(("revision", "origin")).is_in(["own_design", "attributed_import", "revision"]),
        Expr::col(("revision", "file_id")),
    )
    .finally(Expr::null());
    Query::select()
        .columns([
            ("library", "id"),
            ("library", "title"),
            ("library", "source_url"),
            ("library", "creator"),
            ("library", "license"),
            ("library", "file_name"),
            ("file", "kind"),
            ("library", "revision_id"),
            ("presentation", "embedded"),
            ("presentation", "discovery"),
            ("library", "location_id"),
            ("library", "location_name"),
            ("library", "location_revision"),
            ("library", "can_move"),
            ("revision", "original"),
        ])
        .expr_as(license_url, "license_url")
        .expr_as(listed_file, "file_id")
        .expr_as(Expr::exists(restored), "restored")
        .expr_as(file_count, "file_count")
        .from_as("project_library", "library")
        .join_as(
            JoinType::LeftJoin,
            "project_revision_presentations",
            "presentation",
            Expr::col(("presentation", "revision_id")).equals(("library", "revision_id")),
        )
        .join_as(
            JoinType::LeftJoin,
            "project_revision_credits",
            "credit",
            Expr::col(("credit", "revision_id")).equals(("library", "revision_id")),
        )
        .join_as(
            JoinType::InnerJoin,
            "project_file_revisions",
            "revision",
            Expr::col(("revision", "id")).equals(("library", "revision_id")),
        )
        .join_as(
            JoinType::InnerJoin,
            "project_files",
            "file",
            Expr::col(("file", "id")).equals(("revision", "file_id")),
        )
        .and_where(Expr::col(("library", "profile_id")).eq(profile))
        .take()
}

pub(in crate::library) async fn list(
    pool: &PgPool,
    profile: Uuid,
) -> Result<Vec<Project>, sqlx::Error> {
    let (sql, args) = library_selection(profile)
        .order_by(("library", "created_at"), Order::Desc)
        .order_by(("library", "id"), Order::Asc)
        .build_sqlx(PostgresQueryBuilder);
    sqlx::query_as_with(AssertSqlSafe(sql), args)
        .fetch_all(pool)
        .await
        .map(|projects| {
            projects
                .into_iter()
                .map(Project::with_presentation)
                .collect()
        })
}

pub(in crate::library) async fn get<'a>(
    db: impl PgExecutor<'a>,
    profile: Uuid,
    id: Uuid,
) -> Result<Option<Project>, sqlx::Error> {
    let (sql, args) = library_selection(profile)
        .and_where(Expr::col(("library", "id")).eq(id))
        .build_sqlx(PostgresQueryBuilder);
    sqlx::query_as_with(AssertSqlSafe(sql), args)
        .fetch_optional(db)
        .await
}

pub(in crate::library) async fn receipt<'a>(
    db: impl PgExecutor<'a>,
    profile: Uuid,
    import_id: Uuid,
) -> Result<Option<Project>, sqlx::Error> {
    let (sql, args) = library_selection(profile)
        .and_where(Expr::col(("library", "importing_profile_id")).eq(profile))
        .and_where(Expr::col(("library", "import_id")).eq(import_id))
        .build_sqlx(PostgresQueryBuilder);
    sqlx::query_as_with(AssertSqlSafe(sql), args)
        .fetch_optional(db)
        .await
        .map(|project| project.map(Project::with_presentation))
}
