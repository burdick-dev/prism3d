//! SQLite has no writable CTEs. Materialize the same mappings once, in
//! connection-local temporary tables, then copy the graph in FK order.
use sea_query::{Expr, ExprTrait, Query};
use uuid::Uuid;

use super::ApiError;
use crate::database::{Engine, Transaction, expressions, query_tx};

const CONTEXT: &str = "restore_context";
const MODELS: &str = "restore_models";
const FILES: &str = "restore_files";
const REVISIONS: &str = "restore_revisions";

pub(super) async fn copy(
    tx: &mut Transaction<'_>,
    snapshot: Uuid,
    project: Uuid,
    profile: Uuid,
) -> Result<(), ApiError> {
    // Transactional DDL also rolls back on a failed or cancelled restore:
    // nothing survives on the pooled connection, or in the new project.
    maps_sql(
        tx,
        "create temp table restore_context(project blob not null);
         create temp table restore_models(model_id blob primary key, new_id blob not null, name text not null);
         create temp table restore_files(file_id blob primary key, new_id blob not null, model_id blob);
         create temp table restore_revisions(revision_id blob primary key, new_id blob not null,
             derivation_id blob, new_file_id blob not null, number integer not null, save_id blob);",
    )
    .await?;

    let context = Query::insert()
        .into_table(CONTEXT)
        .columns(["project"])
        .values_panic([Expr::val(project)])
        .take();
    query_tx!(tx, context, query_with, execute)?;

    map_files(tx, snapshot).await?;
    map_revisions(tx, snapshot).await?;
    maps_sql(tx, include_str!("copy.sql")).await?;
    record_receipt(tx, profile).await?;
    maps_sql(
        tx,
        "drop table temp.restore_revisions; drop table temp.restore_files;
         drop table temp.restore_models; drop table temp.restore_context;",
    )
    .await
}

async fn maps_sql(tx: &mut Transaction<'_>, sql: &'static str) -> Result<(), ApiError> {
    let Transaction::Sqlite(local) = tx else {
        unreachable!("SQLite restore")
    };
    // The static restore statements use mappings built in this transaction.
    // ast-grep-ignore: owner-handwritten-query
    sqlx::raw_sql(sql).execute(local.connection()?).await?;
    Ok(())
}

async fn map_files(tx: &mut Transaction<'_>, snapshot: Uuid) -> Result<(), ApiError> {
    let models = Query::select()
        .column("model_id")
        .expr(expressions::uuid(Engine::Sqlite))
        .column("name")
        .from("project_snapshot_models")
        .and_where(Expr::col("snapshot_id").eq(snapshot))
        .take();
    let models = Query::insert()
        .into_table(MODELS)
        .columns(["model_id", "new_id", "name"])
        .select_from(models)
        .expect("snapshot model mapping fields")
        .take();
    query_tx!(tx, models, query_with, execute)?;

    let files = Query::select()
        .column("file_id")
        .expr(expressions::uuid(Engine::Sqlite))
        .column("model_id")
        .from("project_snapshot_entries")
        .and_where(Expr::col("snapshot_id").eq(snapshot))
        .and_where(Expr::col("selected"))
        .take();
    let files = Query::insert()
        .into_table(FILES)
        .columns(["file_id", "new_id", "model_id"])
        .select_from(files)
        .expect("snapshot file mapping fields")
        .take();
    query_tx!(tx, files, query_with, execute)?;
    Ok(())
}

async fn map_revisions(tx: &mut Transaction<'_>, snapshot: Uuid) -> Result<(), ApiError> {
    let id = || expressions::uuid(Engine::Sqlite);
    let revisions = Query::select()
        .column(("e", "revision_id"))
        .expr(id())
        .columns([("e", "derivation_id"), ("f", "new_id")])
        // Omitted sibling branches must not leave gaps in the new history.
        .expr(Expr::cust(
            "row_number() over (partition by e.file_id order by r.revision_number)",
        ))
        .expr(Expr::case(Expr::col(("r", "save_id")).is_not_null(), id()))
        .from_as("project_snapshot_entries", "e")
        .join_as(
            sea_query::JoinType::InnerJoin,
            FILES,
            "f",
            Expr::col(("f", "file_id")).equals(("e", "file_id")),
        )
        .join_as(
            sea_query::JoinType::InnerJoin,
            "project_file_revisions",
            "r",
            Expr::col(("r", "id")).equals(("e", "revision_id")),
        )
        .and_where(Expr::col(("e", "snapshot_id")).eq(snapshot))
        .take();
    let revisions = Query::insert()
        .into_table(REVISIONS)
        .columns([
            "revision_id",
            "new_id",
            "derivation_id",
            "new_file_id",
            "number",
            "save_id",
        ])
        .select_from(revisions)
        .expect("snapshot revision mapping fields")
        .take();
    query_tx!(tx, revisions, query_with, execute)?;
    Ok(())
}

async fn record_receipt(tx: &mut Transaction<'_>, profile: Uuid) -> Result<(), ApiError> {
    let receipt = Query::select()
        .expr(profile)
        .expr(expressions::uuid(Engine::Sqlite))
        .column(("v", "new_id"))
        .from_as(REVISIONS, "v")
        .inner_join(
            "project_imports",
            Expr::col(("project_imports", "revision_id")).equals(("v", "revision_id")),
        )
        .take();
    let receipt = Query::insert()
        .into_table("project_imports")
        .columns(["profile_id", "import_id", "revision_id"])
        .select_from(receipt)
        .expect("restored Library receipt fields")
        .take();
    if query_tx!(tx, receipt, query_with, execute)?.rows_affected() != 1 {
        return Err(ApiError::internal("restore Library import"));
    }

    Ok(())
}
