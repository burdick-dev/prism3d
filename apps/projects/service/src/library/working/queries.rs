//! Persisted projections used to publish and reconcile a working directory.

use sea_query::extension::postgres::PgExpr;
use sea_query::{Expr, ExprTrait, JoinType, Order, Query, SelectStatement};
use uuid::Uuid;

use super::{DIRECTORIES, REVISIONS, WORKING_PATHS, Working};

pub(super) fn working_record(id: Uuid) -> SelectStatement {
    let presented = |field| {
        Expr::col(("r", field)).if_null(Expr::col(("details", "embedded")).cast_json_field(field))
    };
    let ready = Expr::col(("w", "generation"))
        .equals(("p", "working_generation"))
        .and(Expr::col(("w", "location_revision")).equals(("p", "location_revision")))
        .if_null(false);
    Query::select()
        .columns([
            ("p", "id"),
            ("p", "title"),
            ("p", "location_id"),
            ("p", "location_revision"),
            ("r", "source_url"),
        ])
        .expr_as(Expr::col(("p", "working_generation")), "generation")
        .expr_as(Expr::col(("p", "support_folders")), "folders")
        .expr_as(presented("creator"), "creator")
        .expr_as(presented("license"), "license")
        .expr_as(
            Expr::cust_with_expr(
                "$1 #>> '{user,license_url}'",
                Expr::col(("credit", "attribution")),
            ),
            "license_url",
        )
        .expr_as(ready, "ready")
        .from_as("projects", "p")
        .join_as(
            JoinType::InnerJoin,
            "project_files",
            "f",
            Expr::col(("f", "project_id")).equals(("p", "id")),
        )
        .join_as(
            JoinType::InnerJoin,
            REVISIONS,
            "r",
            Expr::col(("r", "file_id")).equals(("f", "id")),
        )
        .join_as(
            JoinType::InnerJoin,
            "project_imports",
            "i",
            Expr::col(("i", "revision_id")).equals(("r", "id")),
        )
        .join_as(
            JoinType::LeftJoin,
            "project_revision_presentations",
            "details",
            Expr::col(("details", "revision_id")).equals(("r", "id")),
        )
        .join_as(
            JoinType::LeftJoin,
            "project_revision_credits",
            "credit",
            Expr::col(("credit", "revision_id")).equals(("r", "id")),
        )
        .join_as(
            JoinType::LeftJoin,
            DIRECTORIES,
            "w",
            Expr::col(("w", "project_id")).equals(("p", "id")),
        )
        .and_where(Expr::col(("p", "id")).eq(id))
        .take()
}

pub(super) fn manifest_entries(project: Uuid) -> SelectStatement {
    // Revision number is the save order within one file, not ancestry.
    // A branch saved from an older parent can be the newest working copy.
    let latest = Query::select()
        .columns([
            "id",
            "revision_number",
            "parent_revision_id",
            "origin",
            "original",
        ])
        .from(REVISIONS)
        .and_where(Expr::col("file_id").equals(("f", "id")))
        .order_by("revision_number", Order::Desc)
        .limit(1)
        .take();
    let original = Expr::col(("r", "original"));
    Query::select()
        .columns([
            ("f", "id"),
            ("f", "model_id"),
            ("f", "kind"),
            ("r", "revision_number"),
            ("r", "parent_revision_id"),
            ("r", "origin"),
            ("a", "attribution"),
            ("l", "derivation"),
        ])
        .expr_as(Expr::col(("f", "working_path")).if_null(""), "path")
        .expr_as(
            original
                .clone()
                .cast_json_field("file_name")
                .if_null(Expr::col(("f", "file_name"))),
            "file_name",
        )
        .expr_as(Expr::col(("r", "id")), "revision_id")
        .expr_as(original.clone().is_null(), "rebuilt")
        .expr_as(
            original
                .clone()
                .cast_json_field("size")
                .cast_as("bigint")
                .if_null(0_i64),
            "size",
        )
        .expr_as(original.cast_json_field("sha256").if_null(""), "sha256")
        .from_as("project_files", "f")
        .join_lateral(JoinType::InnerJoin, latest, "r", Expr::val(true))
        .join_as(
            JoinType::InnerJoin,
            "project_revision_credits",
            "a",
            Expr::col(("a", "revision_id")).equals(("r", "id")),
        )
        .join_as(
            JoinType::LeftJoin,
            "project_revision_lineage",
            "l",
            Expr::col(("l", "revision_id")).equals(("r", "id")),
        )
        .and_where(Expr::col(("f", "project_id")).eq(project))
        .order_by(("f", "id"), Order::Asc)
        .take()
}

pub(super) fn current_manifest(work: &Working) -> SelectStatement {
    Query::select()
        .column("manifest")
        .from(DIRECTORIES)
        .and_where(Expr::col("project_id").eq(work.id))
        .and_where(Expr::col("generation").eq(work.generation))
        .and_where(Expr::col("location_revision").eq(work.location_revision))
        .take()
}

pub(super) fn tracked_copies(work: &Working) -> SelectStatement {
    let age = Expr::cust_with_expr(
        "floor(extract(epoch from now() - $1))",
        Expr::col(("r", "saved_at")),
    )
    .cast_as("bigint");
    Query::select()
        .columns([
            ("w", "path"),
            ("w", "revision_id"),
            ("w", "size"),
            ("w", "sha256"),
            ("r", "file_id"),
            ("r", "revision_number"),
            ("f", "model_id"),
            ("f", "kind"),
        ])
        .expr_as(age, "revision_age")
        .from_as(WORKING_PATHS, "w")
        .join_as(
            JoinType::InnerJoin,
            REVISIONS,
            "r",
            Expr::col(("r", "id")).equals(("w", "revision_id")),
        )
        .join_as(
            JoinType::InnerJoin,
            "project_files",
            "f",
            Expr::col(("f", "id"))
                .equals(("r", "file_id"))
                .and(Expr::col(("f", "project_id")).equals(("w", "project_id"))),
        )
        .and_where(Expr::col(("w", "project_id")).eq(work.id))
        .and_where(Expr::col(("w", "location_id")).eq(work.location_id))
        .and_where(Expr::col(("w", "copied_to")).is_not_null())
        .take()
}
