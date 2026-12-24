//! Model membership is current file organization, not revision provenance.
use axum::Json;
use axum::extract::rejection::{JsonRejection, PathRejection};
use axum::extract::{Path, State};
use axum::http::StatusCode;
use sea_query::{Expr, ExprTrait, Query, Returning};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::{ApiError, Library, store};
use crate::Profile;
use crate::database::{Engine, Transaction, expressions, query_tx};

const MODEL_FILE_KINDS: [&str; 3] = ["source", "exchange", "mesh"];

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
    tx: &mut Transaction<'_>,
    project: Uuid,
    model: Uuid,
) -> Result<(), ApiError> {
    let query = Query::select()
        .column("id")
        .from("project_models")
        .and_where(Expr::col("project_id").eq(project))
        .and_where(Expr::col("id").eq(model))
        .take();
    query_tx!(tx, query, query_with, fetch_optional)?.ok_or_else(ApiError::not_found)?;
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

fn model_error(engine: Engine, error: sqlx::Error) -> ApiError {
    if error.as_database_error().is_some_and(|e| {
        e.constraint() == Some("project_model_name")
            || (engine == Engine::Sqlite
                && e.is_unique_violation()
                && e.message()
                    == "UNIQUE constraint failed: project_models.project_id, project_models.name")
    }) {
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
    tx: &mut Transaction<'_>,
    project: Uuid,
    name: &str,
) -> Result<Model, ApiError> {
    let engine = tx.engine();
    let query = Query::insert()
        .into_table("project_models")
        .columns(["project_id", "id", "name"])
        .values_panic([
            Expr::val(project),
            expressions::uuid(engine),
            Expr::val(name),
        ])
        .returning(Returning::new().columns(["id", "name"]))
        .take();
    query_tx!(tx, query, query_as_with, fetch_one).map_err(|error| model_error(engine, error))
}

pub(super) async fn rename(
    State(state): State<Library>,
    profile: Profile,
    path: Result<Path<(Uuid, Uuid)>, PathRejection>,
    body: Result<Json<Name>, JsonRejection>,
) -> Result<Json<Model>, ApiError> {
    let Path((project, id)) = path.map_err(|_rejection| ApiError::not_found())?;
    let mut tx = store::lock_writer(&state.pool, profile.0, project).await?;
    let engine = tx.engine();
    let query = Query::update()
        .table("project_models")
        .value("name", name(body)?)
        .and_where(Expr::col("project_id").eq(project))
        .and_where(Expr::col("id").eq(id))
        .returning(Returning::new().columns(["id", "name"]))
        .take();
    let model = query_tx!(&mut tx, query, query_as_with, fetch_optional)
        .map_err(|error| model_error(engine, error))?
        .ok_or_else(ApiError::not_found)?;
    let query = Query::update()
        .table("project_files")
        .value("working_path", Expr::null())
        .and_where(Expr::col("model_id").eq(id))
        .and_where(Expr::col("working_path").is_not_null())
        .and_where(Expr::col("kind").is_in(MODEL_FILE_KINDS))
        .take();
    query_tx!(&mut tx, query, query_with, execute)?;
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
    let model_changed = store::is_not_distinct_from(Expr::col("model_id"), request.model_id).not();
    let working_path = Expr::case(
        model_changed.and(Expr::col("kind").is_in(MODEL_FILE_KINDS)),
        Expr::null(),
    )
    .finally(Expr::col("working_path"));
    let query = Query::update()
        .table("project_files")
        .value("model_id", request.model_id)
        .value("working_path", working_path)
        .and_where(Expr::col("project_id").eq(project))
        .and_where(Expr::col("id").eq(file))
        .returning(Returning::new().exprs([Expr::cust("id AS file_id"), Expr::col("model_id")]))
        .take();
    let assigned = query_tx!(&mut tx, query, query_as_with, fetch_optional)?
        .ok_or_else(ApiError::not_found)?;
    super::working::commit(&state, tx, project, None, None).await?;
    Ok(Json(assigned))
}
