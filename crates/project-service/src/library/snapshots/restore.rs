//! Fork instead of rewinding the source. The new project references the
//! same immutable content at the same location, but shares no editable paths.
use axum::Json;
use axum::extract::{Path, State, rejection::JsonRejection};
use axum::http::StatusCode;
use serde::{Deserialize, Serialize};
use sqlx::PgTransaction;
use uuid::Uuid;

use super::{ApiError, Library, Profile, SnapshotPath, conflict, label, store, summary};
use crate::library::{rights, working};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Restore {
    request_id: Uuid,
    location_revision: Uuid,
    title: String,
}

#[derive(Serialize)]
pub(super) struct Restored {
    project_id: Uuid,
}

impl Restore {
    async fn replay(
        &self,
        tx: &mut PgTransaction<'_>,
        source: Uuid,
        snapshot: Uuid,
        profile: Uuid,
    ) -> Result<Option<Restored>, ApiError> {
        let receipt: Option<(Uuid, bool, bool)> = sqlx::query_as(
            "select r.project_id, r.snapshot_id=$4 and r.location_revision=$5 and r.title=$6,
                    m.profile_id is not null
             from project_snapshot_restores r left join project_members m
               on m.project_id=r.project_id and m.profile_id=r.restored_by
             where r.source_project_id=$1 and r.restored_by=$2 and r.request_id=$3",
        )
        .bind(source)
        .bind(profile)
        .bind(self.request_id)
        .bind(snapshot)
        .bind(self.location_revision)
        .bind(&self.title)
        .fetch_optional(&mut **tx)
        .await?;
        match receipt {
            None => Ok(None),
            Some((_, _, false)) => Err(ApiError::not_found()),
            Some((_, false, _)) => Err(conflict("This request already restored another project.")),
            Some((project_id, true, true)) => Ok(Some(Restored { project_id })),
        }
    }

    async fn fork(
        &self,
        tx: &mut PgTransaction<'_>,
        source: Uuid,
        snapshot: Uuid,
        profile: Uuid,
    ) -> Result<Uuid, ApiError> {
        let id = sqlx::query_scalar(
            "insert into projects (id, title, location_id)
             select gen_random_uuid(), $2, location_id from projects
             where id=$1 and location_revision=$3 returning id",
        )
        .bind(source)
        .bind(&self.title)
        .bind(self.location_revision)
        .fetch_optional(&mut **tx)
        .await?
        .ok_or_else(|| conflict("The storage location changed. Refresh before restoring."))?;
        sqlx::query(
            "insert into project_members (project_id,profile_id,access) values ($1,$2,'write')",
        )
        .bind(id)
        .bind(profile)
        .execute(&mut **tx)
        .await?;
        sqlx::query(
            "insert into project_snapshot_restores
                (source_project_id, snapshot_id, location_revision, restored_by, request_id, title, project_id)
             values ($1,$2,$3,$4,$5,$6,$7)",
        )
        .bind(source)
        .bind(snapshot)
        .bind(self.location_revision)
        .bind(profile)
        .bind(self.request_id)
        .bind(&self.title)
        .bind(id)
        .execute(&mut **tx)
        .await?;
        let imports = sqlx::query(include_str!("restore.sql"))
            .bind(snapshot)
            .bind(id)
            .bind(profile)
            .execute(&mut **tx)
            .await?;
        if imports.rows_affected() != 1 {
            return Err(ApiError::internal("restore Library import"));
        }
        Ok(id)
    }
}

pub(super) async fn copy(
    State(state): State<Library>,
    profile: Profile,
    path: SnapshotPath,
    body: Result<Json<Restore>, JsonRejection>,
) -> Result<(StatusCode, Json<Restored>), ApiError> {
    let Path((source, snapshot)) = path.map_err(|_| ApiError::not_found())?;
    let mut tx = store::lock_writer(&state.pool, profile.0, source).await?;
    summary(&mut tx, source, snapshot).await?;
    let Json(mut request) =
        body.map_err(|_| ApiError::invalid("Provide valid restore details."))?;
    request.title = label(
        &request.title,
        160,
        "Use a project title of 1 to 160 characters.",
    )?;
    if let Some(previous) = request.replay(&mut tx, source, snapshot, profile.0).await? {
        return Ok((StatusCode::OK, Json(previous)));
    }
    rights::snapshot(&mut tx, source, profile.0, snapshot)
        .await?
        .require_restore()?;
    let lease = state.begin_transfer()?;
    let project_id = request.fork(&mut tx, source, snapshot, profile.0).await?;
    working::commit(&state, tx, project_id, Some(lease), None).await?;
    Ok((StatusCode::CREATED, Json(Restored { project_id })))
}
