use axum::Json;
use axum::extract::{Path, State, rejection::JsonRejection};
use axum::http::StatusCode;
use serde::Deserialize;
use sqlx::PgTransaction;
use uuid::Uuid;

use super::{ApiError, Library, Profile, ProjectPath, Summary, conflict, label, store, summary};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Capture {
    request_id: Uuid,
    generation: i64,
    name: String,
    description: Option<String>,
    #[serde(default)]
    release: bool,
}

impl Capture {
    fn validate(mut self) -> Result<Self, ApiError> {
        self.name = label(
            &self.name,
            100,
            "Use a snapshot name of 1 to 100 characters.",
        )?;
        self.description = self
            .description
            .as_deref()
            .map(str::trim)
            .filter(|notes| !notes.is_empty())
            .map(str::to_owned);
        if let Some(notes) = &self.description
            && (notes.chars().count() > 2000 || notes.contains('\0'))
        {
            return Err(ApiError::invalid(
                "Use up to 2000 characters for snapshot notes.",
            ));
        }
        Ok(self)
    }

    // Test the receipt before the generation: a successful capture can have
    // been followed by another save or release before the client reconnects.
    async fn replay(
        &self,
        tx: &mut PgTransaction<'_>,
        project: Uuid,
        profile: Uuid,
    ) -> Result<Option<Uuid>, ApiError> {
        let receipt: Option<(Uuid, bool)> = sqlx::query_as(
            "select id, generation=$4 and name=$5 and description is not distinct from $6
                    and created_as_release=$7
             from project_snapshots where project_id=$1 and created_by=$2 and request_id=$3",
        )
        .bind(project)
        .bind(profile)
        .bind(self.request_id)
        .bind(self.generation)
        .bind(&self.name)
        .bind(&self.description)
        .bind(self.release)
        .fetch_optional(&mut **tx)
        .await?;
        match receipt {
            Some((_, false)) => Err(conflict("This request already created another snapshot.")),
            _ => Ok(receipt.map(|(id, _)| id)),
        }
    }

    async fn insert(
        &self,
        tx: &mut PgTransaction<'_>,
        project: Uuid,
        profile: Uuid,
    ) -> Result<Uuid, ApiError> {
        let shown = store::get(&mut **tx, profile, project)
            .await?
            .ok_or_else(ApiError::not_found)?
            .with_presentation();
        sqlx::query_scalar(
            "insert into project_snapshots
                (project_id, created_by, request_id, generation, name, description,
                 created_as_release, released_by, title, source_url, creator, license)
             select id, $2::uuid, $3, working_generation, $5, $6,
                    $7, case when $7 then $2::uuid end, $8, $9, $10, $11
             from projects where id=$1 and working_generation=$4 returning id",
        )
        .bind(project)
        .bind(profile)
        .bind(self.request_id)
        .bind(self.generation)
        .bind(&self.name)
        .bind(&self.description)
        .bind(self.release)
        .bind(shown.title)
        .bind(shown.source_url)
        .bind(shown.creator)
        .bind(shown.license)
        .fetch_optional(&mut **tx)
        .await
        .map_err(capture_error)?
        .ok_or_else(|| conflict("The project changed. Refresh and review the saved files first."))
    }
}

fn capture_error(error: sqlx::Error) -> ApiError {
    if error.as_database_error().and_then(|e| e.constraint()) == Some("project_snapshot_name") {
        conflict("A snapshot with that name already exists in this project.")
    } else {
        error.into()
    }
}

pub(super) async fn create(
    State(state): State<Library>,
    profile: Profile,
    path: ProjectPath,
    body: Result<Json<Capture>, JsonRejection>,
) -> Result<(StatusCode, Json<Summary>), ApiError> {
    let Path(project) = path.map_err(|_rejection| ApiError::not_found())?;
    let mut tx = store::lock_writer(&state.pool, profile.0, project).await?;
    let Json(request) =
        body.map_err(|_rejection| ApiError::invalid("Provide valid snapshot details."))?;
    let request = request.validate()?;
    if let Some(id) = request.replay(&mut tx, project, profile.0).await? {
        return Ok((StatusCode::OK, Json(summary(&mut tx, project, id).await?)));
    }
    let id = request.insert(&mut tx, project, profile.0).await?;
    select_files(&mut tx, project, id).await?;
    let result = summary(&mut tx, project, id).await?;
    tx.commit().await?;
    Ok((StatusCode::CREATED, Json(result)))
}

async fn select_files(tx: &mut PgTransaction<'_>, project: Uuid, id: Uuid) -> Result<(), ApiError> {
    sqlx::query(
        "insert into project_snapshot_models (snapshot_id, project_id, model_id, name)
         select $2, project_id, id, name from project_models where project_id=$1",
    )
    .bind(project)
    .bind(id)
    .execute(&mut **tx)
    .await?;
    sqlx::query(include_str!("capture.sql"))
        .bind(project)
        .bind(id)
        .execute(&mut **tx)
        .await?;
    Ok(())
}
