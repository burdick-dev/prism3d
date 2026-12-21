//! Only on the private production socket. No release or printer operations.
use axum::extract::{DefaultBodyLimit, State};
use axum::http::StatusCode;
use axum::response::Response;
use axum::{Json, Router, routing::post};
use serde::Deserialize;
use uuid::Uuid;

use super::{ApiError, Artifact, Library, Profile, records};
use crate::retention::{self, Reference, Target};

pub(in crate::library) fn routes() -> Router<Library> {
    Router::new()
        .route("/gcode/prepare", post(prepare))
        .route("/gcode/original", post(original))
        .route("/gcode/check", post(check))
        .route("/gcode/activate", post(activate))
        .route("/gcode/uncertain", post(uncertain))
        .layer(DefaultBodyLimit::max(1024))
        .layer(axum::middleware::from_fn(crate::no_store))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Selection {
    artifact: Uuid,
    request: Uuid,
    job: Uuid,
}

impl Selection {
    async fn inspected(&self, state: &Library, profile: Profile) -> Result<Artifact, ApiError> {
        let record = records::get(&state.pool, profile.0, self.artifact).await?;
        if record.kind != "gcode"
            || record.plates.len() != 1
            || record.plates[0].number.is_some()
            || !(1..=64 * 1024 * 1024).contains(&record.original.size)
        {
            return Err(ApiError::invalid(
                "Expected a single loose G-code plate up to 64 MiB.",
            ));
        }
        Ok(record)
    }

    fn references(&self, profile: Profile) -> Result<[Reference; 2], ApiError> {
        if self.request == self.job {
            return Err(conflict());
        }
        // Lock in stable order, including on a conflicting retry.
        let mut ids = [self.request, self.job];
        ids.sort_unstable();
        Ok(ids.map(|id| Reference {
            id,
            profile: profile.0,
            target: Target::Artifact(self.artifact),
        }))
    }

    async fn pending(&self, state: &Library, profile: Profile) -> Result<Artifact, ApiError> {
        self.protected(state, profile, None).await
    }

    async fn protected(
        &self,
        state: &Library,
        profile: Profile,
        change: Option<retention::Change>,
    ) -> Result<Artifact, ApiError> {
        let artifact = self.inspected(state, profile).await?;
        let mut tx = state.pool.begin().await?;
        // Acquire both locks in the same order as preparation. The request
        // stays pending; only this execution can become live or uncertain.
        for reference in self.references(profile)? {
            if reference.id == self.job
                && let Some(change) = change
            {
                let expected = match change {
                    retention::Change::Start => retention::State::Live,
                    retention::Change::Uncertain => retention::State::Uncertain,
                    _ => return Err(conflict()),
                };
                match reference.apply_in(&mut tx, change).await {
                    Ok(value) if value == expected => continue,
                    Err(retention::Error::Database(error)) => return Err(error.into()),
                    _ => return Err(conflict()),
                }
            }
            if reference.lock(&mut tx).await? != Some(retention::State::Pending) {
                return Err(conflict());
            }
        }
        tx.commit().await?;
        Ok(artifact)
    }
}

fn conflict() -> ApiError {
    ApiError(
        StatusCode::CONFLICT,
        "Production references are not in the required state.",
    )
}

async fn prepare(
    State(state): State<Library>,
    profile: Profile,
    Json(selection): Json<Selection>,
) -> Result<Json<[u8; 32]>, ApiError> {
    let artifact = selection.inspected(&state, profile).await?;
    let mut tx = state.pool.begin().await?;
    for reference in selection.references(profile)? {
        match reference.acquire_in(&mut tx).await {
            Ok(retention::State::Pending) => {}
            Err(retention::Error::Database(error)) => return Err(error.into()),
            _ => return Err(conflict()),
        }
    }
    tx.commit().await?;
    Ok(Json(artifact.original.sha256.bytes()))
}

async fn original(
    State(state): State<Library>,
    profile: Profile,
    Json(selection): Json<Selection>,
) -> Result<Response, ApiError> {
    let artifact = selection.pending(&state, profile).await?;
    super::serve(&state, artifact, state.begin_transfer()?).await
}

async fn check(
    State(state): State<Library>,
    profile: Profile,
    Json(selection): Json<Selection>,
) -> Result<Json<[u8; 32]>, ApiError> {
    let artifact = selection.pending(&state, profile).await?;
    Ok(Json(artifact.original.sha256.bytes()))
}

async fn activate(
    State(state): State<Library>,
    profile: Profile,
    Json(selection): Json<Selection>,
) -> Result<Json<[u8; 32]>, ApiError> {
    let artifact = selection
        .protected(&state, profile, Some(retention::Change::Start))
        .await?;
    Ok(Json(artifact.original.sha256.bytes()))
}

async fn uncertain(
    State(state): State<Library>,
    profile: Profile,
    Json(selection): Json<Selection>,
) -> Result<Json<[u8; 32]>, ApiError> {
    let artifact = selection
        .protected(&state, profile, Some(retention::Change::Uncertain))
        .await?;
    Ok(Json(artifact.original.sha256.bytes()))
}
