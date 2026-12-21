use std::collections::BTreeMap;

use axum::extract::{
    DefaultBodyLimit, Path, State,
    rejection::{JsonRejection, PathRejection},
};
use axum::http::StatusCode;
use axum::routing::{get, put};
use axum::{Json, Router};
use serde::{Deserialize, Serialize};
use sqlx::PgTransaction;
use uuid::Uuid;

use super::{ApiError, Effective, KINDS, Layers, Rule, Scope};
use crate::Profile;
use crate::library::{Library, settings, store};

pub(in crate::library) fn routes() -> Router<Library> {
    Router::new()
        .route("/api/projects/revision-policies", get(read).put(write))
        .route(
            "/api/projects/revision-policies/locations/{location}",
            get(read).put(write),
        )
        .route_layer(axum::middleware::from_fn(crate::library::require_admin))
        .route(
            "/api/projects/library/{id}/revision-policies",
            get(read).put(write),
        )
        .route(
            "/api/projects/library/{id}/revisions/{revision}/pin",
            put(pin),
        )
        .route(
            "/api/projects/artifacts/{id}/pin",
            get(artifact_status).put(pin_artifact),
        )
        .layer(DefaultBodyLimit::max(4096))
}

type Target = Result<Path<BTreeMap<String, Uuid>>, PathRejection>;

fn scope(path: Target) -> Result<Scope, ApiError> {
    let Path(ids) = path.map_err(|_| ApiError::not_found())?;
    match (ids.get("id"), ids.get("location")) {
        (Some(&id), None) => Ok(Scope::Project(id)),
        (None, Some(&id)) => Ok(Scope::Location(id)),
        (None, None) if ids.is_empty() => Ok(Scope::Workshop),
        _ => Err(ApiError::not_found()),
    }
}

#[derive(Serialize)]
struct Snapshot {
    revision: String,
    policies: BTreeMap<&'static str, Effective>,
}

impl Layers {
    fn snapshot(&self) -> Json<Snapshot> {
        Json(Snapshot {
            revision: self.revision(),
            policies: KINDS
                .into_iter()
                .map(|kind| (kind, self.effective(kind)))
                .collect(),
        })
    }
}

async fn read(
    State(state): State<Library>,
    profile: Profile,
    path: Target,
) -> Result<Json<Snapshot>, ApiError> {
    let scope = scope(path)?;
    let mut tx = state.pool.begin().await?;
    if let Scope::Project(id) = scope {
        sqlx::query("set transaction isolation level repeatable read, read only")
            .execute(&mut *tx)
            .await?;
        store::writer_location(&mut *tx, profile.0, id, false).await?;
    }
    Ok(Layers::load(&mut tx, scope).await?.snapshot())
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Update {
    revision: String,
    kind: String,
    // Only an explicit null is a reset. A missing field is a malformed save.
    #[serde(deserialize_with = "Deserialize::deserialize")]
    policy: Option<Rule>,
}

impl Update {
    fn validate(&self) -> Result<(), ApiError> {
        if !KINDS.contains(&self.kind.as_str()) {
            return Err(ApiError::invalid("Choose a file kind."));
        }
        if self.policy.is_some_and(|rule| !rule.valid_limits()) {
            return Err(ApiError::invalid(
                "Choose 1–1440 minutes and a retention amount of 1–10000.",
            ));
        }
        Ok(())
    }
}

impl Rule {
    fn valid_limits(self) -> bool {
        (1..=1440).contains(&self.minutes) && (1..=10000).contains(&self.amount)
    }
}

async fn write(
    State(state): State<Library>,
    profile: Profile,
    path: Target,
    body: Result<Json<Update>, JsonRejection>,
) -> Result<Json<Snapshot>, ApiError> {
    let scope = scope(path)?;
    let Json(update) = body.map_err(|_| ApiError::invalid("Send a valid revision policy."))?;
    update.validate()?;
    let mut tx = match scope {
        Scope::Project(id) => store::lock_writer(&state.pool, profile.0, id).await?,
        _ => state.pool.begin().await?,
    };
    settings::lock(&mut tx).await?;
    let mut layers = Layers::load(&mut tx, scope).await?;
    if layers.revision() != update.revision {
        return Err(ApiError(
            StatusCode::CONFLICT,
            "Revision policies changed. Reload them before saving.",
        ));
    }
    layers.save(&mut tx, scope, update).await?;
    tx.commit().await?;
    Ok(layers.snapshot())
}

impl Layers {
    async fn save(
        &mut self,
        tx: &mut PgTransaction<'_>,
        scope: Scope,
        update: Update,
    ) -> Result<(), ApiError> {
        let rules = match scope {
            Scope::Project(_) => &mut self.project,
            Scope::Location(_) => &mut self.location,
            Scope::Workshop => &mut self.workshop,
        };
        if let Some(rule) = update.policy {
            rules.overrides.insert(update.kind, rule);
        } else {
            rules.overrides.remove(&update.kind);
        }
        rules.version = Uuid::new_v4();
        let rules = &*rules;
        let query = match scope {
            Scope::Workshop => {
                sqlx::query("update project_storage_settings set revision_rules=$1 where singleton")
                    .bind(rules)
            }
            Scope::Location(id) => {
                sqlx::query("update project_storage_locations set revision_rules=$1 where id=$2")
                    .bind(rules)
                    .bind(id)
            }
            Scope::Project(id) => sqlx::query("update projects set revision_rules=$1 where id=$2")
                .bind(rules)
                .bind(id),
        };
        query.execute(&mut **tx).await?;
        Ok(())
    }
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Pin {
    pinned: bool,
}

#[derive(Serialize, sqlx::FromRow)]
struct Protection {
    pinned: bool,
    protected: bool,
}

type ArtifactPath = Result<Path<Uuid>, PathRejection>;

async fn artifact_status(
    State(state): State<Library>,
    profile: Profile,
    path: ArtifactPath,
) -> Result<Json<Protection>, ApiError> {
    let Path(id) = path.map_err(|_| ApiError::not_found())?;
    // Neither a hold nor a provenance link grants access to its other end.
    sqlx::query_as(
        "select a.pinned, a.pinned or exists (
            select from project_production_references where artifact_id=a.id and state <> 'released'
         ) or exists (
            select from project_file_revisions where source_artifact_id=a.id
         ) as protected
         from project_artifacts a where a.id=$1 and a.profile_id=$2",
    )
    .bind(id)
    .bind(profile.0)
    .fetch_optional(&state.pool)
    .await?
    .map(Json)
    .ok_or_else(ApiError::not_found)
}

async fn pin_artifact(
    State(state): State<Library>,
    profile: Profile,
    path: ArtifactPath,
    body: Result<Json<Pin>, JsonRejection>,
) -> Result<Json<Pin>, ApiError> {
    let Path(id) = path.map_err(|_| ApiError::not_found())?;
    let Json(pin) = body.map_err(|_| ApiError::invalid("Choose whether to pin this artifact."))?;
    let result =
        sqlx::query("update project_artifacts set pinned=$3 where id=$1 and profile_id=$2")
            .bind(id)
            .bind(profile.0)
            .bind(pin.pinned)
            .execute(&state.pool)
            .await?;
    if result.rows_affected() != 1 {
        return Err(ApiError::not_found());
    }
    Ok(Json(pin))
}

async fn pin(
    State(state): State<Library>,
    profile: Profile,
    path: Result<Path<(Uuid, Uuid)>, PathRejection>,
    body: Result<Json<Pin>, JsonRejection>,
) -> Result<Json<Pin>, ApiError> {
    let Path((id, revision)) = path.map_err(|_| ApiError::not_found())?;
    let Json(pin) = body.map_err(|_| ApiError::invalid("Choose whether to pin this revision."))?;
    let mut tx = store::lock_writer(&state.pool, profile.0, id).await?;
    let result = sqlx::query(
        "update project_file_revisions r set pinned=$3 from project_files f
         where f.project_id=$1 and f.id=r.file_id and r.id=$2",
    )
    .bind(id)
    .bind(revision)
    .bind(pin.pinned)
    .execute(&mut *tx)
    .await?;
    if result.rows_affected() != 1 {
        return Err(ApiError::not_found());
    }
    tx.commit().await?;
    Ok(Json(pin))
}
