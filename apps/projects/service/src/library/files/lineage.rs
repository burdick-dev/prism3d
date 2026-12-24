//! The parent of a revision records an edit. Its inputs record the other
//! files used to make it. Neither is inferred from membership in a model.
use std::collections::HashSet;

use axum::Json;
use axum::extract::multipart::Field;
use axum::extract::rejection::{JsonRejection, PathRejection};
use axum::extract::{Path, State};
use axum::http::StatusCode;
use sea_query::{
    CommonTableExpression, Expr, ExprTrait, JoinType, Query, SelectStatement, UnionType, WithClause,
};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::{ApiError, Library, Profile, Saved, store, upload};
use crate::database::{Engine, Transaction, query_tx};

fn project_revisions(project: Uuid) -> SelectStatement {
    Query::select()
        .from_as("project_file_revisions", "r")
        .join_as(
            JoinType::InnerJoin,
            "project_files",
            "f",
            Expr::col(("f", "id")).equals(("r", "file_id")),
        )
        .and_where(Expr::col(("f", "project_id")).eq(project))
        .take()
}

#[derive(Deserialize, Serialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub(in crate::library) struct Derivation {
    pub(super) revision_ids: Vec<Uuid>,
    tool: Option<String>,
    settings: Option<String>,
}

impl Derivation {
    pub(super) async fn read(mut field: Field<'_>) -> Result<Self, ApiError> {
        // The JSON can include multi-byte settings and 32 UUIDs. Bound it
        // separately from the uploaded file, before allocating the full body.
        let mut bytes = Vec::new();
        while let Some(chunk) = field.chunk().await.map_err(upload::multipart_failed)? {
            if bytes.len() + chunk.len() > 16 * 1024 {
                return Err(ApiError::invalid("The input description is too large."));
            }
            bytes.extend_from_slice(&chunk);
        }
        let inputs: Self = serde_json::from_slice(&bytes)
            .map_err(|_parse_error| ApiError::invalid("Provide valid revision inputs."))?;
        inputs.validate()
    }

    fn validate(self) -> Result<Self, ApiError> {
        let count = self.revision_ids.len();
        if !(1..=32).contains(&count)
            || self.revision_ids.iter().collect::<HashSet<_>>().len() != count
        {
            return Err(ApiError::invalid(
                "Choose 1 to 32 distinct input revisions.",
            ));
        }
        Ok(Self {
            tool: description(self.tool, 120)?,
            settings: description(self.settings, 1024)?,
            ..self
        })
    }

    pub(super) async fn check_sources(
        &self,
        tx: &mut Transaction<'_>,
        project: Uuid,
        output_file: Option<Uuid>,
    ) -> Result<(), ApiError> {
        let query = project_revisions(project)
            .column(("r", "file_id"))
            .and_where(Expr::col(("r", "id")).is_in(self.revision_ids.iter().copied()))
            .take();
        let files: Vec<Uuid> = query_tx!(tx, query, query_scalar_with, fetch_all)?;
        if files.len() != self.revision_ids.len() {
            return Err(ApiError::not_found());
        }
        if output_file.is_some_and(|file| files.contains(&file)) {
            return Err(ApiError::invalid(
                "Choose inputs from other files. Use a parent revision for edits.",
            ));
        }
        Ok(())
    }

    pub(super) async fn insert(
        &self,
        tx: &mut Transaction<'_>,
        project: Uuid,
        profile: Uuid,
        output: &Saved,
        on_save: bool,
    ) -> Result<(), ApiError> {
        let query = Query::insert()
            .into_table("project_derivations")
            .columns([
                "project_id",
                "file_id",
                "revision_id",
                "tool",
                "settings",
                "recorded_by",
                "on_save",
            ])
            .values_panic([
                Expr::val(project),
                Expr::val(output.file_id),
                Expr::val(output.revision_id),
                Expr::val(self.tool.as_deref()),
                Expr::val(self.settings.as_deref()),
                Expr::val(profile),
                Expr::val(on_save),
            ])
            .take();
        query_tx!(tx, query, query_with, execute)?;
        self.insert_ordered_inputs(tx, project, output.revision_id)
            .await
    }

    async fn insert_ordered_inputs(
        &self,
        tx: &mut Transaction<'_>,
        project: Uuid,
        revision: Uuid,
    ) -> Result<(), ApiError> {
        // Validation bounds the list to 32 distinct revisions. Resolve each file
        // and keep the supplied order in one INSERT … SELECT on both engines.
        let mut positions = sea_query::CaseStatement::new();
        for (position, id) in (1_i32..).zip(&self.revision_ids) {
            positions = positions.case(Expr::col("id").eq(*id), position);
        }
        let source = Query::select()
            .expr(project)
            .expr(revision)
            .columns(["file_id", "id"])
            .expr(positions.cast_as("integer"))
            .from("project_file_revisions")
            .and_where(Expr::col("id").is_in(self.revision_ids.iter().copied()))
            .take();
        let query = Query::insert()
            .into_table("project_revision_inputs")
            .columns([
                "project_id",
                "revision_id",
                "input_file_id",
                "input_revision_id",
                "position",
            ])
            .select_from(source)
            .expect("input revisions supply all five fields")
            .take();
        let result = query_tx!(tx, query, query_with, execute)?;
        if result.rows_affected() != self.revision_ids.len() as u64 {
            return Err(ApiError::not_found());
        }
        Ok(())
    }
}

fn description(value: Option<String>, maximum: usize) -> Result<Option<String>, ApiError> {
    let Some(text) = value else { return Ok(None) };
    if text.contains('\0') || text.chars().count() > maximum {
        return Err(ApiError::invalid(
            "Use up to 120 characters for the tool and 1024 for settings.",
        ));
    }
    Ok((!text.trim().is_empty()).then_some(text))
}

/// Walk forward through edits and inputs once, under the same project lock
/// as copy publication. A dependent cannot be an input, and a copy already
/// froze the credit of every revision it depended on.
async fn check_annotation(
    tx: &mut Transaction<'_>,
    output: Uuid,
    sources: &[Uuid],
) -> Result<(), ApiError> {
    let cycle = Query::select()
        .expr(1_i32)
        .from("affected")
        .and_where(Expr::col("id").is_in(sources.iter().copied()))
        .take();
    let copied = Query::select()
        .expr(1_i32)
        .from("affected")
        .inner_join(
            "project_file_revisions",
            Expr::col(("project_file_revisions", "source_revision_id")).equals(("affected", "id")),
        )
        .take();
    let query = Query::select()
        .expr(Expr::exists(cycle))
        .expr(Expr::exists(copied))
        .with_cte(affected_revisions(tx.engine(), output))
        .take();
    let (cycle, copied): (bool, bool) = query_tx!(tx, query, query_as_with, fetch_one)?;
    if cycle {
        return Err(ApiError(
            StatusCode::CONFLICT,
            "These inputs would make the revision depend on itself.",
        ));
    }
    if copied {
        return Err(ApiError(
            StatusCode::CONFLICT,
            "A copy depends on this history. Save a new revision to record inputs.",
        ));
    }
    Ok(())
}

fn affected_revisions(engine: Engine, output: Uuid) -> WithClause {
    let dependents = Query::select()
        .column(("project_revision_edges", "child"))
        .from("affected")
        .inner_join(
            "project_revision_edges",
            Expr::col(("project_revision_edges", "source")).equals(("affected", "id")),
        )
        .take();
    let output = match engine {
        Engine::Postgres => Expr::val(output).cast_as("uuid"),
        Engine::Sqlite => Expr::val(output),
    };
    let affected = Query::select()
        .expr(output)
        .union(UnionType::Distinct, dependents)
        .take();
    WithClause::new()
        .recursive(true)
        .cte(
            CommonTableExpression::new()
                .table_name("affected")
                .column("id")
                .query(affected)
                .to_owned(),
        )
        .to_owned()
}

pub(in crate::library) async fn record_inputs(
    State(state): State<Library>,
    profile: Profile,
    path: Result<Path<(Uuid, Uuid)>, PathRejection>,
    body: Result<Json<Derivation>, JsonRejection>,
) -> Result<Json<Derivation>, ApiError> {
    let Path((project, revision)) = path.map_err(|_rejection| ApiError::not_found())?;
    // Serialize graph changes on this project. Two simultaneous updates
    // must not both pass a cycle check against the same old graph.
    let mut tx = store::lock_writer(&state.pool, profile.0, project).await?;
    let Json(request) =
        body.map_err(|_rejection| ApiError::invalid("Provide valid revision inputs."))?;
    let inputs = request.validate()?;
    let query = project_revisions(project)
        .column(("r", "file_id"))
        .expr_as(Expr::col(("r", "id")), "revision_id")
        .and_where(Expr::col(("r", "id")).eq(revision))
        .take();
    let output: Saved = query_tx!(&mut tx, query, query_as_with, fetch_optional)?
        .ok_or_else(ApiError::not_found)?;
    let query = Query::select()
        .column("derivation")
        .from("project_revision_lineage")
        .and_where(Expr::col("revision_id").eq(revision))
        .take();
    let existing: Option<sqlx::types::Json<Derivation>> =
        query_tx!(&mut tx, query, query_scalar_with, fetch_optional)?;
    if let Some(previous) = existing {
        if previous.0 != inputs {
            return Err(ApiError(
                StatusCode::CONFLICT,
                "Inputs already recorded. Save a new revision to use different inputs.",
            ));
        }
        return Ok(Json(inputs));
    }
    inputs
        .check_sources(&mut tx, project, Some(output.file_id))
        .await?;
    check_annotation(&mut tx, revision, &inputs.revision_ids).await?;
    inputs
        .insert(&mut tx, project, profile.0, &output, false)
        .await?;
    crate::library::working::commit(&state, tx, project, None, None).await?;
    Ok(Json(inputs))
}
