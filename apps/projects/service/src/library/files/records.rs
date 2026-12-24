use axum::http::StatusCode;
use sea_query::{Expr, ExprTrait, Func, JoinType, OnConflict, Order, Query};
use serde::Serialize;
use sqlx::types::Json;
use uuid::Uuid;

use super::{ApiError, History, Save, Saved, Source, extension, kind, models, store};
use crate::database::{Pool, Transaction, expressions, query_tx};
use crate::library::credit;
use crate::library::policies::{Layers, Revision};

mod sqlite;

#[derive(sqlx::FromRow, Serialize)]
pub(super) struct FileHistory {
    id: Uuid,
    model_id: Option<Uuid>,
    file_name: String,
    kind: String,
    revisions: Json<Vec<Revision>>,
}

async fn history_rows(
    tx: &mut Transaction<'_>,
    profile: Uuid,
    project: Uuid,
) -> Result<Vec<FileHistory>, sqlx::Error> {
    let Transaction::Postgres(conn) = tx else {
        return sqlite::history_rows(tx, profile, project).await;
    };
    // PostgreSQL assembles the ordered JSON with membership-gated provenance and UTC fields.
    // ast-grep-ignore: owner-handwritten-query
    sqlx::query_as(include_str!("history.sql"))
        .bind(profile)
        .bind(project)
        .fetch_all(&mut **conn)
        .await
}

pub(super) async fn history(
    pool: &Pool,
    profile: Uuid,
    project: Uuid,
) -> Result<History, ApiError> {
    // A concurrent reassignment must not leave a file referencing a model
    // missing from the returned list. Read both in the same snapshot.
    let mut tx = store::snapshot(pool).await?;
    let mut files = history_rows(&mut tx, profile, project).await?;
    if files.is_empty() {
        return Err(ApiError::not_found());
    }
    // Reassignment and renaming change the path even when revision IDs
    // stay the same. Pair this snapshot with only its own publication.
    let query = Query::select()
        .column("working_generation")
        .from("projects")
        .and_where(Expr::col("id").eq(project))
        .take();
    let generation = query_tx!(&mut tx, query, query_scalar_with, fetch_one)?;
    let rules = Layers::project(&mut tx, project).await?;
    let protected = protected_revisions(&mut tx, project)
        .await?
        .into_iter()
        .collect();
    for file in &mut files {
        rules
            .rule(&file.kind)
            .annotate(&mut file.revisions, &protected);
    }
    let query = Query::select()
        .columns(["id", "name"])
        .from("project_models")
        .and_where(Expr::col("project_id").eq(project))
        .order_by_expr(
            expressions::folded(tx.engine(), Expr::col("name")),
            Order::Asc,
        )
        .order_by("id", Order::Asc)
        .take();
    let models = query_tx!(&mut tx, query, query_as_with, fetch_all)?;
    tx.commit().await?;
    Ok(History {
        generation,
        models,
        files,
    })
}

async fn protected_revisions(
    tx: &mut Transaction<'_>,
    project: Uuid,
) -> Result<Vec<Uuid>, sqlx::Error> {
    // Shared recursive closure: an input reached from many holds is visited once.
    const QUERY: &str = include_str!("protected.sql");
    match tx {
        Transaction::Postgres(conn) => {
            // ast-grep-ignore: owner-handwritten-query
            sqlx::query_scalar(QUERY)
                .bind(project)
                .fetch_all(&mut **conn)
                .await
        }
        Transaction::Sqlite(local) => {
            // ast-grep-ignore: owner-handwritten-query
            sqlx::query_scalar(QUERY)
                .bind(project)
                .fetch_all(local.connection()?)
                .await
        }
    }
}

impl Save<'_> {
    pub(super) async fn replay(&self, tx: &mut Transaction<'_>) -> Result<Option<Saved>, ApiError> {
        let Source::Upload(save_id) = self.source else {
            return Ok(None);
        };
        let engine = tx.engine();
        let matches = Expr::col(("f", "project_id"))
            .eq(self.project)
            .and(store::is_not_distinct_from(
                Expr::col(("r", "parent_revision_id")),
                self.parent,
            ))
            .and(expressions::same_json(
                engine,
                Expr::col(("r", "original")),
                Expr::val(store::json_value(Some(&self.file.original))?),
            ))
            .and(Expr::col(("r", "source_artifact_id")).is_null())
            .and(store::is_not_distinct_from(
                Expr::col(("r", "save_model_id")),
                self.model,
            ))
            .and(expressions::same_json(
                engine,
                Expr::col(("lineage", "derivation")),
                Expr::val(store::json_value(self.derivation.as_ref())?),
            ))
            .and(store::is_not_distinct_from(
                Expr::col(("r", "source_url")),
                self.source_url.as_deref(),
            ));
        let query = Query::select()
            .columns([("r", "file_id"), ("r", "id")])
            .expr_as(matches, "matches")
            .from_as("project_file_revisions", "r")
            .join_as(
                JoinType::InnerJoin,
                "project_files",
                "f",
                Expr::col(("f", "id")).equals(("r", "file_id")),
            )
            .join_as(
                JoinType::LeftJoin,
                "project_revision_lineage",
                "lineage",
                Expr::col(("lineage", "revision_id"))
                    .equals(("r", "id"))
                    .and(Expr::col(("lineage", "on_save"))),
            )
            .join_as(
                JoinType::InnerJoin,
                "project_members",
                "m",
                Expr::col(("m", "project_id"))
                    .equals(("f", "project_id"))
                    .and(Expr::col(("m", "profile_id")).equals(("r", "saved_by"))),
            )
            .and_where(Expr::col(("r", "saved_by")).eq(self.profile))
            .and_where(Expr::col(("r", "save_id")).eq(save_id))
            .and_where(Expr::col(("m", "access")).eq("write"))
            .take();
        let existing: Option<(Uuid, Uuid, bool)> =
            query_tx!(tx, query, query_as_with, fetch_optional)?;
        match existing {
            Some((file_id, revision_id, true)) => Ok(Some(Saved {
                file_id,
                revision_id,
            })),
            Some(_) => Err(save_conflict()),
            None => Ok(None),
        }
    }

    async fn check_parent(&self, tx: &mut Transaction<'_>) -> Result<Option<Uuid>, ApiError> {
        let Some(parent) = self.parent else {
            return Ok(None);
        };
        let query = Query::select()
            .column(("f", "id"))
            .expr(store::revision_file_name(tx.engine(), "r", "f"))
            .from_as("project_files", "f")
            .join_as(
                JoinType::InnerJoin,
                "project_file_revisions",
                "r",
                Expr::col(("r", "file_id")).equals(("f", "id")),
            )
            .and_where(Expr::col(("f", "project_id")).eq(self.project))
            .and_where(Expr::col(("r", "id")).eq(parent))
            .take();
        let (id, name): (Uuid, String) =
            query_tx!(tx, query, query_as_with, fetch_optional)?.ok_or_else(ApiError::not_found)?;
        if extension(&name) != extension(&self.file.original.file_name) {
            return Err(ApiError::invalid(
                "Keep the same file extension or add a separate file.",
            ));
        }
        Ok(Some(id))
    }

    pub(in crate::library) async fn check_targets(
        &self,
        tx: &mut Transaction<'_>,
    ) -> Result<Option<Uuid>, ApiError> {
        let file = self.check_parent(tx).await?;
        if let Some(model) = self.model {
            if file.is_some() {
                return Err(ApiError::invalid("Revisions keep their file's model."));
            }
            models::require(tx, self.project, model).await?;
        }
        if let Some(inputs) = &self.derivation {
            inputs.check_sources(tx, self.project, file).await?;
        }
        Ok(file)
    }

    async fn new_file(&self, tx: &mut Transaction<'_>) -> Result<Uuid, sqlx::Error> {
        let name = &self.file.original.file_name;
        let kind = match self.source {
            Source::Artifact(_) => "sliced",
            _ => kind(name),
        };
        let query = Query::insert()
            .into_table("project_files")
            .columns(["id", "project_id", "file_name", "kind", "model_id"])
            .values_panic([
                expressions::uuid(tx.engine()),
                Expr::val(self.project),
                Expr::val(name),
                Expr::val(kind),
                Expr::val(self.model),
            ])
            .returning_col("id")
            .take();
        query_tx!(tx, query, query_scalar_with, fetch_one)
    }

    /// A browser edit gets a distinct working path. Only an external review
    /// can adopt the editable copy in place.
    pub(in crate::library) async fn publish_upload(
        &self,
        tx: &mut Transaction<'_>,
    ) -> Result<Saved, ApiError> {
        let saved = self.publish(tx).await?;
        if self.parent.is_some() {
            let query = Query::update()
                .table("project_files")
                .value("working_path", Expr::null())
                .and_where(Expr::col("id").eq(saved.file_id))
                .and_where(Expr::col("working_path").is_not_null())
                .take();
            query_tx!(tx, query, query_with, execute)?;
        }
        Ok(saved)
    }

    pub(super) async fn publish(&self, tx: &mut Transaction<'_>) -> Result<Saved, ApiError> {
        let file_id = match self.check_targets(tx).await? {
            Some(id) => id,
            None => self.new_file(tx).await?,
        };
        let saved = self.insert_revision(tx, file_id).await?;
        self.record_credit(tx, saved.revision_id).await?;
        if let Some(inputs) = &self.derivation {
            inputs
                .insert(tx, self.project, self.profile, &saved, true)
                .await?;
        }
        Ok(saved)
    }

    async fn record_credit(
        &self,
        tx: &mut Transaction<'_>,
        revision: Uuid,
    ) -> Result<(), ApiError> {
        let method = match self.source {
            // The group records credit with its matching entry.
            Source::Grouped(_) => return Ok(()),
            Source::External { .. } => "working_directory",
            Source::Upload(_) | Source::Artifact(_) => "device",
        };
        credit::record(tx, revision, method, None, self.file.embedded.as_ref()).await
    }

    async fn insert_revision(
        &self,
        tx: &mut Transaction<'_>,
        file_id: Uuid,
    ) -> Result<Saved, ApiError> {
        let manifest = self.file.parts.as_ref().map(|p| p.manifest());
        let digest = manifest
            .map(store::manifest_digest)
            .transpose()
            .map_err(ApiError::internal_cause("hash manifest"))?;
        // The project lock serializes numbering, not ancestry. Saving from an
        // earlier parent creates a sibling, never a replacement for its child.
        let (origin, saved_by, save_id, reviewer, captured_by) = match self.source {
            Source::External { automatic: true } => {
                ("external", None, None, None, Some(self.profile))
            }
            Source::External { automatic: false } => {
                ("external", None, None, Some(self.profile), None)
            }
            Source::Artifact(_) => (
                "local_upload",
                Some(self.profile),
                Some(Uuid::new_v4()),
                None,
                None,
            ),
            Source::Upload(id) | Source::Grouped(id) => {
                let origin = self.parent.map_or("local_upload", |_| "parent");
                (origin, Some(self.profile), Some(id), None, None)
            }
        };
        let source_artifact = match self.source {
            Source::Artifact(id) => Some(id),
            _ => None,
        };
        let mut conflict = OnConflict::columns(["saved_by", "save_id"]);
        conflict.do_nothing();
        let query = Query::insert()
            .into_table("project_file_revisions")
            .columns([
                "id",
                "file_id",
                "revision_number",
                "parent_revision_id",
                "saved_by",
                "saved_at",
                "origin",
                "save_id",
                "original",
                "manifest",
                "manifest_sha256",
                "save_model_id",
                "reviewed_by",
                "captured_by",
                "source_url",
                "source_artifact_id",
            ])
            .values_panic([
                expressions::uuid(tx.engine()),
                Expr::val(file_id),
                next_revision_number(file_id).into(),
                Expr::val(self.parent),
                Expr::val(saved_by),
                expressions::clock(tx.engine()),
                Expr::val(origin),
                Expr::val(save_id),
                Expr::val(store::json_value(Some(&self.file.original))?),
                Expr::val(store::json_value(manifest)?),
                Expr::val(digest.map(|hash| hash.to_vec())),
                Expr::val(self.model),
                Expr::val(reviewer),
                Expr::val(captured_by),
                Expr::val(self.source_url.as_deref()),
                Expr::val(source_artifact),
            ])
            .on_conflict(conflict)
            .returning(
                Query::returning().exprs([Expr::cust("id AS revision_id"), Expr::col("file_id")]),
            )
            .take();
        query_tx!(tx, query, query_as_with, fetch_optional)?.ok_or_else(save_conflict)
    }
}

fn next_revision_number(file: Uuid) -> sea_query::SelectStatement {
    let max = Func::max(Expr::col("revision_number"));
    Query::select()
        .expr(Expr::from(Func::coalesce([max.into(), Expr::val(0)])).add(1))
        .from("project_file_revisions")
        .and_where(Expr::col("file_id").eq(file))
        .take()
}

fn save_conflict() -> ApiError {
    ApiError(
        StatusCode::CONFLICT,
        "This save ID was already used for a different file or revision.",
    )
}
