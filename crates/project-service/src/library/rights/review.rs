//! A new edit or external capture has its own rights, not a copy of its
//! parent's declaration. Attach the first review without touching its credit.
use axum::extract::rejection::{JsonRejection, PathRejection};
use axum::extract::{DefaultBodyLimit, Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::{Json, Router, routing::put};
use serde::Deserialize;
use sqlx::PgTransaction;
use uuid::Uuid;

use super::{ApiError, Permission};
use crate::library::{Library, Profile, intake, store};

pub(in crate::library) fn routes() -> Router<Library> {
    Router::new().route(
        "/api/projects/library/{id}/revisions/{revision}/permission",
        put(declare).layer(DefaultBodyLimit::max(super::REVIEW_BYTES)),
    )
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Declaration {
    location_revision: Uuid,
    permission: Permission,
}

async fn declare(
    State(state): State<Library>,
    profile: Profile,
    path: Result<Path<(Uuid, Uuid)>, PathRejection>,
    headers: HeaderMap,
    body: Result<Json<Declaration>, JsonRejection>,
) -> Result<StatusCode, ApiError> {
    intake::require_local(&headers, profile)?;
    let Path((project, revision)) = path.map_err(|_| ApiError::not_found())?;
    let mut tx = store::lock_writer(&state.pool, profile.0, project).await?;
    let Json(request) =
        body.map_err(|_| ApiError::invalid("Provide a valid permission review."))?;
    request.permission.validate()?;
    let (private, previous) = request.check(&mut tx, profile.0, project, revision).await?;
    if !private {
        return Err(ApiError(
            StatusCode::CONFLICT,
            "Review the current storage location and project audience.",
        ));
    }
    match previous {
        Some(true) => return Ok(StatusCode::NO_CONTENT),
        Some(false) => {
            return Err(ApiError(
                StatusCode::CONFLICT,
                "This revision already has a review.",
            ));
        }
        None => {}
    }
    reserve_review(&mut tx, project).await?;
    let review = request.permission.save(&mut tx, revision).await?;
    sqlx::query(
        "update project_revision_credits set review_id=$2
         where revision_id=$1 and review_id is null returning revision_id",
    )
    .bind(revision)
    .bind(review)
    .fetch_one(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn reserve_review(tx: &mut PgTransaction<'_>, project: Uuid) -> Result<(), ApiError> {
    // Never wait here: the mover may need the writer lock we already hold.
    let exclusive: bool = sqlx::query_scalar(
        "select pg_try_advisory_xact_lock(hashtextextended($1::uuid::text, 16))",
    )
    .bind(project)
    .fetch_one(&mut **tx)
    .await?;
    if !exclusive {
        return Err(ApiError(
            StatusCode::CONFLICT,
            "A copy is in progress. Review the destination again when it finishes.",
        ));
    }
    Ok(())
}

impl Declaration {
    // The same project lock serializes moves, restores, review and publication.
    // An existing review is immutable, even if the proposed uses are narrower.
    async fn check(
        &self,
        tx: &mut PgTransaction<'_>,
        actor: Uuid,
        project: Uuid,
        revision: Uuid,
    ) -> Result<(bool, Option<bool>), ApiError> {
        sqlx::query_as(
            "select p.location_revision=$4 and not exists (
                select from project_members m where m.project_id=p.id and m.profile_id<>$1
             ), case when u.id is not null then
                u.profile_id=$1 and u.location_id=p.location_id and
                jsonb_strip_nulls(jsonb_build_object(
                    'basis',u.basis,'uses',u.uses,'evidence',u.evidence
                ))=jsonb_strip_nulls($5::jsonb) end
             from projects p join project_files f on f.project_id=p.id
             join project_file_revisions r on r.file_id=f.id
             join project_revision_credits c on c.revision_id=r.id
             left join project_usage_reviews u on u.id=c.review_id
             where p.id=$2 and r.id=$3 and coalesce(r.saved_by,r.reviewed_by,r.captured_by)=$1",
        )
        .bind(actor)
        .bind(project)
        .bind(revision)
        .bind(self.location_revision)
        .bind(sqlx::types::Json(&self.permission))
        .fetch_optional(&mut **tx)
        .await?
        .ok_or_else(ApiError::not_found)
    }
}
