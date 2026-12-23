//! Model membership is current file organization, not revision provenance.
use axum::Json;
use axum::extract::rejection::{JsonRejection, PathRejection};
use axum::extract::{Path, State};
use axum::http::StatusCode;
use serde::{Deserialize, Serialize};
use sqlx::PgTransaction;
use uuid::Uuid;

use super::{ApiError, Library, store};
use crate::Profile;

#[derive(Serialize, sqlx::FromRow)]
pub(super) struct Model {
    pub(super) id: Uuid,
    pub(super) name: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Name {
    name: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Assignment {
    // Missing is not the same as deliberately moving to project level.
    #[serde(deserialize_with = "Deserialize::deserialize")]
    model_id: Option<Uuid>,
}

#[derive(Serialize, sqlx::FromRow)]
pub(super) struct Assigned {
    file_id: Uuid,
    model_id: Option<Uuid>,
}

pub(super) async fn require(
    tx: &mut PgTransaction<'_>,
    project: Uuid,
    model: Uuid,
) -> Result<(), ApiError> {
    sqlx::query("select id from project_models where project_id=$1 and id=$2")
        .bind(project)
        .bind(model)
        .fetch_optional(&mut **tx)
        .await?
        .ok_or_else(ApiError::not_found)?;
    Ok(())
}

fn name(body: Result<Json<Name>, JsonRejection>) -> Result<String, ApiError> {
    let Json(request) = body.map_err(|_rejection| ApiError::invalid("Provide a model name."))?;
    valid_name(&request.name)
}

pub(super) fn valid_name(value: &str) -> Result<String, ApiError> {
    let name = value.trim();
    if !(1..=80).contains(&name.chars().count()) || name.chars().any(char::is_control) {
        return Err(ApiError::invalid("Use a model name of 1 to 80 characters."));
    }
    Ok(name.to_owned())
}

fn model_error(error: sqlx::Error) -> ApiError {
    if error.as_database_error().and_then(|e| e.constraint()) == Some("project_model_name") {
        ApiError(
            StatusCode::CONFLICT,
            "A model with that name already exists in this project.",
        )
    } else {
        error.into()
    }
}

pub(super) async fn create(
    State(state): State<Library>,
    profile: Profile,
    path: Result<Path<Uuid>, PathRejection>,
    body: Result<Json<Name>, JsonRejection>,
) -> Result<(StatusCode, Json<Model>), ApiError> {
    let Path(project) = path.map_err(|_rejection| ApiError::not_found())?;
    let mut tx = store::lock_writer(&state.pool, profile.0, project).await?;
    let model = insert(&mut tx, project, &name(body)?).await?;
    super::working::commit(&state, tx, project, None, None).await?;
    Ok((StatusCode::CREATED, Json(model)))
}

pub(super) async fn insert(
    tx: &mut PgTransaction<'_>,
    project: Uuid,
    name: &str,
) -> Result<Model, ApiError> {
    sqlx::query_as(
        "insert into project_models (project_id, id, name) values ($1, gen_random_uuid(), $2)
         returning id, name",
    )
    .bind(project)
    .bind(name)
    .fetch_one(&mut **tx)
    .await
    .map_err(model_error)
}

pub(super) async fn rename(
    State(state): State<Library>,
    profile: Profile,
    path: Result<Path<(Uuid, Uuid)>, PathRejection>,
    body: Result<Json<Name>, JsonRejection>,
) -> Result<Json<Model>, ApiError> {
    let Path((project, id)) = path.map_err(|_rejection| ApiError::not_found())?;
    let mut tx = store::lock_writer(&state.pool, profile.0, project).await?;
    let model = sqlx::query_as(
        "update project_models set name=$3 where project_id=$1 and id=$2 returning id, name",
    )
    .bind(project)
    .bind(id)
    .bind(name(body)?)
    .fetch_optional(&mut *tx)
    .await
    .map_err(model_error)?
    .ok_or_else(ApiError::not_found)?;
    sqlx::query(
        "update project_files set working_path=null where model_id=$1 and working_path is not null
         and kind in ('source','exchange','mesh')",
    )
    .bind(id)
    .execute(&mut *tx)
    .await?;
    super::working::commit(&state, tx, project, None, None).await?;
    Ok(Json(model))
}

pub(super) async fn assign(
    State(state): State<Library>,
    profile: Profile,
    path: Result<Path<(Uuid, Uuid)>, PathRejection>,
    body: Result<Json<Assignment>, JsonRejection>,
) -> Result<Json<Assigned>, ApiError> {
    let Path((project, file)) = path.map_err(|_rejection| ApiError::not_found())?;
    let mut tx = store::lock_writer(&state.pool, profile.0, project).await?;
    let Json(request) =
        body.map_err(|_rejection| ApiError::invalid("Choose a model or project files."))?;
    if let Some(model) = request.model_id {
        require(&mut tx, project, model).await?;
    }
    let assigned = sqlx::query_as(
        "update project_files set model_id=$3,
             working_path=case when model_id is distinct from $3 and kind in ('source','exchange','mesh')
                               then null else working_path end
         where project_id=$1 and id=$2
         returning id as file_id, model_id",
    )
    .bind(project)
    .bind(file)
    .bind(request.model_id)
    .fetch_optional(&mut *tx)
    .await?
    .ok_or_else(ApiError::not_found)?;
    super::working::commit(&state, tx, project, None, None).await?;
    Ok(Json(assigned))
}
