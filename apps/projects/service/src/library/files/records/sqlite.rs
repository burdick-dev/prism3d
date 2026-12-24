use sea_query::{Expr, ExprTrait, JoinType, Order, Query};
use uuid::Uuid;

use super::{FileHistory, store};
use crate::database::{Engine, Transaction, expressions, query_tx};

pub(super) async fn history_rows(
    tx: &mut Transaction<'_>,
    profile: Uuid,
    project: Uuid,
) -> Result<Vec<FileHistory>, sqlx::Error> {
    // Match the snapshot, visibility and save ordering of history.sql. UUIDs
    // are BLOBs, and nested attribution and lineage must not become JSON strings.
    let query = Query::select()
        .columns([
            ("f", "id"),
            ("f", "model_id"),
            ("f", "file_name"),
            ("f", "kind"),
        ])
        .expr_as(revisions(tx.now(), profile), "revisions")
        .from_as("project_members", "member")
        .join_as(
            JoinType::InnerJoin,
            "project_files",
            "f",
            Expr::col(("f", "project_id")).equals(("member", "project_id")),
        )
        .join_as(
            JoinType::InnerJoin,
            "project_file_revisions",
            "r",
            Expr::col(("r", "file_id")).equals(("f", "id")),
        )
        .join_as(
            JoinType::LeftJoin,
            "project_revision_lineage",
            "lineage",
            Expr::col(("lineage", "revision_id")).equals(("r", "id")),
        )
        .join_as(
            JoinType::LeftJoin,
            "project_revision_credits",
            "a",
            Expr::col(("a", "revision_id")).equals(("r", "id")),
        )
        .join_as(
            JoinType::LeftJoin,
            "project_file_revisions",
            "source",
            Expr::col(("source", "id")).equals(("r", "source_revision_id")),
        )
        .join_as(
            JoinType::LeftJoin,
            "project_files",
            "source_file",
            Expr::col(("source_file", "id")).equals(("source", "file_id")),
        )
        .join_as(
            JoinType::LeftJoin,
            "project_members",
            "source_member",
            Expr::col(("source_member", "project_id"))
                .equals(("source_file", "project_id"))
                .and(Expr::col(("source_member", "profile_id")).eq(profile)),
        )
        .and_where(Expr::col(("member", "profile_id")).eq(profile))
        .and_where(Expr::col(("member", "project_id")).eq(project))
        .group_by_col(("f", "id"))
        .order_by_expr(Expr::col(("r", "saved_at")).min(), Order::Asc)
        .order_by(("f", "id"), Order::Asc)
        .take();
    query_tx!(tx, query, query_as_with, fetch_all)
}

fn revisions(now: Expr, profile: Uuid) -> Expr {
    let engine = Engine::Sqlite;
    let uuid = |table, col| expressions::json_uuid(engine, Expr::col((table, col)));
    let column = |key| Expr::col(("r", key));
    let age = expressions::epoch_micros(engine, now)
        .sub(expressions::epoch_micros(engine, column("saved_at")));
    let day = Expr::cust("cast(replace(substr(r.saved_at, 1, 10), '-', '') as integer)");
    let facts = Expr::cust_with_exprs(
        "json_object(
            'id', ?, 'parent_revision_id', ?,
            'derivation', json(lineage.derivation), 'attribution', json(a.attribution),
            'file_name', ?, 'size', r.original->'size', 'sha256', r.original->'sha256',
            'automatic', json(case when r.captured_by is null then 'false' else 'true' end),
            'pinned', json(case when r.pinned then 'true' else 'false' end),
            'age_us', ?, 'day', ?, 'saved_at', ?, 'saved_by', ?, 'origin', r.origin
        )",
        [
            uuid("r", "id"),
            uuid("r", "parent_revision_id"),
            store::revision_file_name(engine, "r", "f"),
            age,
            day,
            expressions::json_timestamp(engine, column("saved_at")),
            uuid("r", "saved_by"),
        ],
    );
    Expr::cust_with_exprs(
        "json_group_array(json_patch(?, case
            when r.saved_by=? and r.source_artifact_id is not null then
                json_object('source_artifact_id', ?)
            when source_member.profile_id is not null then
                json_object('source_revision', json_object('project_id', ?, 'revision_id', ?))
            else '{}' end) order by r.revision_number)",
        [
            facts,
            Expr::val(profile),
            uuid("r", "source_artifact_id"),
            uuid("source_member", "project_id"),
            uuid("r", "source_revision_id"),
        ],
    )
}
