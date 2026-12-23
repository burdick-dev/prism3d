//! The parent of a revision records an edit. Its inputs record the other
//! files used to make it. Neither is inferred from membership in a model.
use std::collections::HashSet;

use axum::Json;
use axum::extract::multipart::Field;
use axum::extract::rejection::{JsonRejection, PathRejection};
use axum::extract::{Path, State};
use axum::http::StatusCode;
use serde::{Deserialize, Serialize};
use sqlx::PgTransaction;
use uuid::Uuid;

use super::{ApiError, Library, Profile, Saved, store, upload};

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
        tx: &mut PgTransaction<'_>,
        project: Uuid,
        output_file: Option<Uuid>,
    ) -> Result<(), ApiError> {
        let files: Vec<Uuid> = sqlx::query_scalar(
            "select r.file_id from project_file_revisions r
             join project_files f on f.id = r.file_id
             where f.project_id = $1 and r.id = any($2)",
        )
        .bind(project)
        .bind(&self.revision_ids)
        .fetch_all(&mut **tx)
        .await?;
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
        tx: &mut PgTransaction<'_>,
        project: Uuid,
        profile: Uuid,
        output: &Saved,
        on_save: bool,
    ) -> Result<(), ApiError> {
        sqlx::query(
            "insert into project_derivations
                (project_id, file_id, revision_id, tool, settings, recorded_by, on_save)
             values ($1, $2, $3, $4, $5, $6, $7)",
        )
        .bind(project)
        .bind(output.file_id)
        .bind(output.revision_id)
        .bind(&self.tool)
        .bind(&self.settings)
        .bind(profile)
        .bind(on_save)
        .execute(&mut **tx)
        .await?;
        let result = sqlx::query(
            "insert into project_revision_inputs
                (project_id, revision_id, input_file_id, input_revision_id, position)
             select $1, $2, r.file_id, r.id, ord
             from unnest($3::uuid[]) with ordinality as inputs(id, ord)
             join project_file_revisions r on r.id = inputs.id",
        )
        .bind(project)
        .bind(output.revision_id)
        .bind(&self.revision_ids)
        .execute(&mut **tx)
        .await?;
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
    tx: &mut PgTransaction<'_>,
    output: Uuid,
    sources: &[Uuid],
) -> Result<(), ApiError> {
    let (cycle, copied): (bool, bool) = sqlx::query_as(
        "with recursive affected(id) as (
            select $1::uuid
            union
            select e.child from affected a join project_revision_edges e on e.source=a.id
         )
         select exists(select from affected where id=any($2)),
                exists(select from affected a join project_file_revisions r on r.source_revision_id=a.id)",
    )
    .bind(output)
    .bind(sources)
    .fetch_one(&mut **tx)
    .await?;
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
    let output: Saved = sqlx::query_as(
        "select r.file_id, r.id as revision_id from project_file_revisions r
         join project_files f on f.id = r.file_id where f.project_id = $1 and r.id = $2",
    )
    .bind(project)
    .bind(revision)
    .fetch_optional(&mut *tx)
    .await?
    .ok_or_else(ApiError::not_found)?;
    let existing: Option<sqlx::types::Json<Derivation>> = sqlx::query_scalar(
        "select derivation from project_revision_lineage where revision_id = $1",
    )
    .bind(revision)
    .fetch_optional(&mut *tx)
    .await?;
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
