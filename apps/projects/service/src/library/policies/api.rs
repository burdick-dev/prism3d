use std::collections::BTreeMap;

use axum::extract::{
    DefaultBodyLimit, Path, State,
    rejection::{JsonRejection, PathRejection},
};
use axum::http::StatusCode;
use axum::routing::{get, put};
use axum::{Json, Router};
use sea_query::{Expr, ExprTrait, JoinType, PostgresQueryBuilder, Query};
use sea_query_sqlx::SqlxBinder;
use serde::{Deserialize, Serialize};
use sqlx::{AssertSqlSafe, PgTransaction};
use uuid::Uuid;

use super::{ApiError, Effective, KINDS, LOCATIONS, Layers, PROJECTS, Rule, SETTINGS, Scope};
use crate::Profile;
use crate::library::{Library, artifacts::lifecycle, settings, store};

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
    let Path(ids) = path.map_err(|_rejection| ApiError::not_found())?;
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
        set_project_read_snapshot(&mut tx).await?;
        store::writer_location(&mut *tx, profile.0, id, false).await?;
    }
    Ok(Layers::load(&mut tx, scope).await?.snapshot())
}

async fn set_project_read_snapshot(tx: &mut PgTransaction<'_>) -> Result<(), sqlx::Error> {
    // PostgreSQL transaction configuration keeps the permission check and policy layers on one snapshot.
    // ast-grep-ignore: owner-handwritten-query
    sqlx::query("set transaction isolation level repeatable read, read only")
        .execute(&mut **tx)
        .await?;
    Ok(())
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
    let Json(update) =
        body.map_err(|_rejection| ApiError::invalid("Send a valid revision policy."))?;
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
        let rules = serde_json::to_value(&rules.0)
            .map_err(ApiError::internal_cause("encode revision policies"))?;
        let (table, owner) = match scope {
            Scope::Workshop => (SETTINGS, Expr::col("singleton")),
            Scope::Location(id) => (LOCATIONS, Expr::col("id").eq(id)),
            Scope::Project(id) => (PROJECTS, Expr::col("id").eq(id)),
        };
        let (sql, args) = Query::update()
            .table(table)
            .value("revision_rules", rules)
            .and_where(owner)
            .build_sqlx(PostgresQueryBuilder);
        sqlx::query_with(AssertSqlSafe(sql), args)
            .execute(&mut **tx)
            .await?;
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
    let Path(id) = path.map_err(|_rejection| ApiError::not_found())?;
    // Neither a hold nor a provenance link grants access to its other end.
    let (sql, args) = Query::select()
        .column(("a", "pinned"))
        .expr_as(Expr::col(("r", "state")).eq("kept"), "protected")
        .from_as("project_artifacts", "a")
        .join_as(
            JoinType::InnerJoin,
            "project_artifact_retention",
            "r",
            Expr::col(("r", "artifact_id")).equals(("a", "id")),
        )
        .and_where(Expr::col(("a", "id")).eq(id))
        .and_where(Expr::col(("a", "profile_id")).eq(profile.0))
        .and_where(Expr::col(("r", "state")).ne("removed"))
        .build_sqlx(PostgresQueryBuilder);
    sqlx::query_as_with(AssertSqlSafe(sql), args)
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
    let Path(id) = path.map_err(|_rejection| ApiError::not_found())?;
    let Json(pin) =
        body.map_err(|_rejection| ApiError::invalid("Choose whether to pin this artifact."))?;
    let mut tx = state.pool.begin().await?;
    lifecycle::pin(&mut tx, profile.0, id, pin.pinned).await?;
    tx.commit().await?;
    Ok(Json(pin))
}

async fn pin(
    State(state): State<Library>,
    profile: Profile,
    path: Result<Path<(Uuid, Uuid)>, PathRejection>,
    body: Result<Json<Pin>, JsonRejection>,
) -> Result<Json<Pin>, ApiError> {
    let Path((id, revision)) = path.map_err(|_rejection| ApiError::not_found())?;
    let Json(pin) =
        body.map_err(|_rejection| ApiError::invalid("Choose whether to pin this revision."))?;
    let mut tx = store::lock_writer(&state.pool, profile.0, id).await?;
    const REVISIONS: &str = "project_file_revisions";
    const FILES: &str = "project_files";
    let (sql, args) = Query::update()
        .table(REVISIONS)
        .value("pinned", pin.pinned)
        .from(FILES)
        .and_where(Expr::col((FILES, "project_id")).eq(id))
        .and_where(Expr::col((FILES, "id")).equals((REVISIONS, "file_id")))
        .and_where(Expr::col((REVISIONS, "id")).eq(revision))
        .build_sqlx(PostgresQueryBuilder);
    let result = sqlx::query_with(AssertSqlSafe(sql), args)
        .execute(&mut *tx)
        .await?;
    if result.rows_affected() != 1 {
        return Err(ApiError::not_found());
    }
    tx.commit().await?;
    Ok(Json(pin))
}
