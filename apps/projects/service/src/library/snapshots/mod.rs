//! A snapshot selects saved revisions. Neither capture nor comparison reads
//! working copies, which may be unpublished, edited or on an offline drive.
mod capture;
mod export;
mod restore;

use axum::extract::rejection::{JsonRejection, PathRejection};
use axum::extract::{DefaultBodyLimit, Path, State};
use axum::http::StatusCode;
use axum::routing::{get, post, put};
use axum::{Json, Router};
use sea_query::extension::postgres::PgExpr;
use sea_query::{
    Asterisk, Expr, ExprTrait, Func, JoinType, Order, PostgresQueryBuilder, Query, SelectStatement,
};
use sea_query_sqlx::SqlxBinder;
use serde::{Deserialize, Serialize};
use sqlx::{AssertSqlSafe, PgPool, PgTransaction};
use uuid::Uuid;

use super::{ApiError, Library, Profile, models::Model, store};

type ProjectPath = Result<Path<Uuid>, PathRejection>;
type SnapshotPath = Result<Path<(Uuid, Uuid)>, PathRejection>;

const SNAPSHOTS: &str = "project_snapshots";
const SUMMARIES: &str = "project_snapshot_summaries";

pub(super) fn routes() -> Router<Library> {
    Router::new()
        .route(
            "/api/projects/library/{id}/snapshots",
            get(list).post(capture::create),
        )
        .route("/api/projects/library/{id}/snapshots/{snapshot}", get(show))
        .route(
            "/api/projects/library/{id}/snapshots/{snapshot}/download",
            get(export::download),
        )
        .route(
            "/api/projects/library/{id}/snapshots/{snapshot}/release",
            put(release),
        )
        .route(
            "/api/projects/library/{id}/snapshots/{snapshot}/restore",
            post(restore::copy),
        )
        .layer(DefaultBodyLimit::max(16 * 1024))
}

#[derive(Serialize, sqlx::FromRow)]
struct Summary {
    id: Uuid,
    name: String,
    description: Option<String>,
    created_by: Uuid,
    created_at: String,
    generation: i64,
    release: bool,
    file_count: i64,
}

#[derive(Serialize)]
struct Listing {
    snapshots: Vec<Summary>,
}

#[derive(Serialize, sqlx::FromRow)]
struct Detail {
    #[serde(flatten)]
    #[sqlx(flatten)]
    summary: Summary,
    project_id: Uuid,
    title: String,
    source_url: Option<String>,
    creator: Option<String>,
    license: Option<String>,
    #[sqlx(skip)]
    models: Vec<Model>,
    #[sqlx(skip)]
    files: Vec<Entry>,
    #[sqlx(skip)]
    dependencies: Vec<Entry>,
}

#[derive(Serialize, sqlx::FromRow)]
struct Entry {
    id: Uuid,
    model_id: Option<Uuid>,
    kind: String,
    file_name: String,
    revision_id: Uuid,
    revision_number: i32,
    parent_revision_id: Option<Uuid>,
    origin: String,
    attribution: serde_json::Value,
    derivation: Option<serde_json::Value>,
    size: Option<i64>,
    sha256: Option<String>,
    #[serde(skip)]
    selected: bool,
}

async fn list(
    State(state): State<Library>,
    profile: Profile,
    path: ProjectPath,
) -> Result<Json<Listing>, ApiError> {
    let Path(project) = path.map_err(|_rejection| ApiError::not_found())?;
    listing(&state.pool, profile.0, project).await.map(Json)
}

async fn listing(pool: &PgPool, profile: Uuid, project: Uuid) -> Result<Listing, ApiError> {
    let (sql, args) = Query::select()
        .expr(1_i32)
        .from("project_members")
        .and_where(Expr::col("project_id").eq(project))
        .and_where(Expr::col("profile_id").eq(profile))
        .build_sqlx(PostgresQueryBuilder);
    sqlx::query_with(AssertSqlSafe(sql), args)
        .fetch_optional(pool)
        .await?
        .ok_or_else(ApiError::not_found)?;
    let (sql, args) = visible_summaries(profile, project)
        .order_by(("s", "created_at"), Order::Desc)
        .order_by(("s", "id"), Order::Asc)
        .build_sqlx(PostgresQueryBuilder);
    let snapshots = sqlx::query_as_with(AssertSqlSafe(sql), args)
        .fetch_all(pool)
        .await?;
    Ok(Listing { snapshots })
}

fn visible_summaries(profile: Uuid, project: Uuid) -> SelectStatement {
    Query::select()
        .column(("s", Asterisk))
        .from_as(SUMMARIES, "s")
        .join_as(
            JoinType::InnerJoin,
            "project_members",
            "m",
            Expr::col(("m", "project_id")).equals(("s", "project_id")),
        )
        .and_where(Expr::col(("s", "project_id")).eq(project))
        .and_where(Expr::col(("m", "profile_id")).eq(profile))
        .take()
}

async fn show(
    State(state): State<Library>,
    profile: Profile,
    path: SnapshotPath,
) -> Result<Json<Detail>, ApiError> {
    let Path((project, snapshot)) = path.map_err(|_rejection| ApiError::not_found())?;
    detail(&state.pool, profile.0, project, snapshot)
        .await
        .map(Json)
}

async fn detail(
    pool: &PgPool,
    profile: Uuid,
    project: Uuid,
    snapshot: Uuid,
) -> Result<Detail, ApiError> {
    let (sql, args) = visible_summaries(profile, project)
        .columns([
            ("p", "title"),
            ("p", "source_url"),
            ("p", "creator"),
            ("p", "license"),
        ])
        .join_as(
            JoinType::InnerJoin,
            SNAPSHOTS,
            "p",
            Expr::col(("p", "id")).equals(("s", "id")),
        )
        .and_where(Expr::col(("s", "id")).eq(snapshot))
        .build_sqlx(PostgresQueryBuilder);
    let mut item: Detail = sqlx::query_as_with(AssertSqlSafe(sql), args)
        .fetch_optional(pool)
        .await?
        .ok_or_else(ApiError::not_found)?;
    let (sql, args) = Query::select()
        .expr_as(Expr::col("model_id"), "id")
        .column("name")
        .from("project_snapshot_models")
        .and_where(Expr::col("snapshot_id").eq(snapshot))
        .order_by_expr(Func::lower(Expr::col("name")).into(), Order::Asc)
        .order_by("model_id", Order::Asc)
        .build_sqlx(PostgresQueryBuilder);
    item.models = sqlx::query_as_with(AssertSqlSafe(sql), args)
        .fetch_all(pool)
        .await?;
    let (sql, args) = snapshot_entries(snapshot).build_sqlx(PostgresQueryBuilder);
    let entries: Vec<Entry> = sqlx::query_as_with(AssertSqlSafe(sql), args)
        .fetch_all(pool)
        .await?;
    (item.files, item.dependencies) = entries.into_iter().partition(|entry| entry.selected);
    Ok(item)
}

fn snapshot_entries(snapshot: Uuid) -> SelectStatement {
    let original = Expr::col(("r", "original"));
    Query::select()
        .columns([
            ("e", "selected"),
            ("e", "model_id"),
            ("f", "kind"),
            ("e", "revision_id"),
            ("r", "revision_number"),
            ("r", "parent_revision_id"),
            ("r", "origin"),
            ("a", "attribution"),
            ("l", "derivation"),
        ])
        .expr_as(Expr::col(("e", "file_id")), "id")
        .expr_as(
            original
                .clone()
                .cast_json_field("file_name")
                .if_null(Expr::col(("f", "file_name"))),
            "file_name",
        )
        .expr_as(
            original.clone().cast_json_field("size").cast_as("bigint"),
            "size",
        )
        .expr_as(original.cast_json_field("sha256"), "sha256")
        .from_as("project_snapshot_entries", "e")
        .join_as(
            JoinType::InnerJoin,
            "project_files",
            "f",
            Expr::col(("f", "id")).equals(("e", "file_id")),
        )
        .join_as(
            JoinType::InnerJoin,
            "project_file_revisions",
            "r",
            Expr::col(("r", "id")).equals(("e", "revision_id")),
        )
        .join_as(
            JoinType::InnerJoin,
            "project_revision_credits",
            "a",
            Expr::col(("a", "revision_id")).equals(("r", "id")),
        )
        .join_as(
            JoinType::LeftJoin,
            "project_revision_lineage",
            "l",
            Expr::col(("l", "revision_id")).equals(("e", "derivation_id")),
        )
        .and_where(Expr::col(("e", "snapshot_id")).eq(snapshot))
        .order_by_expr(
            Func::lower(Expr::col(("f", "file_name"))).into(),
            Order::Asc,
        )
        .order_by(("f", "id"), Order::Asc)
        .order_by(("r", "revision_number"), Order::Asc)
        .take()
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Release {}

async fn release(
    State(state): State<Library>,
    profile: Profile,
    path: SnapshotPath,
    body: Result<Json<Release>, JsonRejection>,
) -> Result<Json<Summary>, ApiError> {
    let Path((project, snapshot)) = path.map_err(|_rejection| ApiError::not_found())?;
    let mut tx = store::lock_writer(&state.pool, profile.0, project).await?;
    let Json(Release {}) =
        body.map_err(|_rejection| ApiError::invalid("Send an empty release request."))?;
    let result = mark_release(&mut tx, project, snapshot, profile.0).await?;
    tx.commit().await?;
    Ok(Json(result))
}

async fn mark_release(
    tx: &mut PgTransaction<'_>,
    project: Uuid,
    snapshot: Uuid,
    profile: Uuid,
) -> Result<Summary, ApiError> {
    let (sql, args) = Query::update()
        .table(SNAPSHOTS)
        .value("released_by", profile)
        .and_where(Expr::col("project_id").eq(project))
        .and_where(Expr::col("id").eq(snapshot))
        .and_where(Expr::col("released_by").is_null())
        .build_sqlx(PostgresQueryBuilder);
    sqlx::query_with(AssertSqlSafe(sql), args)
        .execute(&mut **tx)
        .await?;
    summary(tx, project, snapshot).await
}

async fn summary(
    tx: &mut PgTransaction<'_>,
    project: Uuid,
    snapshot: Uuid,
) -> Result<Summary, ApiError> {
    let (sql, args) = Query::select()
        .column(Asterisk)
        .from(SUMMARIES)
        .and_where(Expr::col("project_id").eq(project))
        .and_where(Expr::col("id").eq(snapshot))
        .build_sqlx(PostgresQueryBuilder);
    sqlx::query_as_with(AssertSqlSafe(sql), args)
        .fetch_optional(&mut **tx)
        .await?
        .ok_or_else(ApiError::not_found)
}

fn label(value: &str, limit: usize, message: &'static str) -> Result<String, ApiError> {
    let name = value.trim();
    if !(1..=limit).contains(&name.chars().count()) || name.chars().any(char::is_control) {
        return Err(ApiError::invalid(message));
    }
    Ok(name.to_owned())
}

fn conflict(message: &'static str) -> ApiError {
    ApiError(StatusCode::CONFLICT, message)
}
