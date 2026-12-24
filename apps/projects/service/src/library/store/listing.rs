//! Shared read projection for the Library and import receipts.
use sea_query::{Asterisk, Expr, ExprTrait, Func, JoinType, Order, Query, SelectStatement};
use uuid::Uuid;

use super::Project;
use crate::database::{Engine, Pool, Read, expressions, query_pool, query_read};

fn library_selection(engine: Engine, profile: Uuid) -> SelectStatement {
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
    let license_url = match engine {
        Engine::Postgres => Func::cust("jsonb_extract_path_text")
            .args([
                Expr::col(("credit", "attribution")),
                Expr::val("user"),
                Expr::val("license_url"),
            ])
            .into(),
        Engine::Sqlite => expressions::json_text(
            engine,
            expressions::json_text(engine, Expr::col(("credit", "attribution")), "user"),
            "license_url",
        ),
    };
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
    pool: &Pool,
    profile: Uuid,
) -> Result<Vec<Project>, sqlx::Error> {
    let query = library_selection(pool.engine(), profile)
        .order_by(("library", "created_at"), Order::Desc)
        .order_by(("library", "id"), Order::Asc)
        .take();
    query_pool!(pool, query, query_as_with, fetch_all).map(|projects: Vec<Project>| {
        projects
            .into_iter()
            .map(Project::with_presentation)
            .collect()
    })
}

pub(in crate::library) async fn get<'a, 't: 'a>(
    db: impl Into<Read<'a, 't>>,
    profile: Uuid,
    id: Uuid,
) -> Result<Option<Project>, sqlx::Error> {
    let db = db.into();
    let query = library_selection(db.engine(), profile)
        .and_where(Expr::col(("library", "id")).eq(id))
        .take();
    query_read!(db, query, query_as_with, fetch_optional)
}

pub(in crate::library) async fn receipt<'a, 't: 'a>(
    db: impl Into<Read<'a, 't>>,
    profile: Uuid,
    import_id: Uuid,
) -> Result<Option<Project>, sqlx::Error> {
    let db = db.into();
    let query = library_selection(db.engine(), profile)
        .and_where(Expr::col(("library", "importing_profile_id")).eq(profile))
        .and_where(Expr::col(("library", "import_id")).eq(import_id))
        .take();
    query_read!(db, query, query_as_with, fetch_optional)
        .map(|project| project.map(Project::with_presentation))
}
