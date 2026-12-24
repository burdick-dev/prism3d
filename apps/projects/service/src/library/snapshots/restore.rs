//! Fork instead of rewinding the source. The new project references the
//! same immutable content at the same location, but shares no editable paths.
use axum::Json;
use axum::extract::{Path, State, rejection::JsonRejection};
use axum::http::StatusCode;
use sea_query::{Expr, ExprTrait, Func, JoinType, PostgresQueryBuilder, Query, Returning};
use sea_query_sqlx::SqlxBinder;
use serde::{Deserialize, Serialize};
use sqlx::{AssertSqlSafe, PgTransaction};
use uuid::Uuid;

use super::{ApiError, Library, Profile, SnapshotPath, conflict, label, store, summary};
use crate::library::working;

const RESTORES: &str = "project_snapshot_restores";
const MEMBERS: &str = "project_members";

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
        let (sql, args) = Query::select()
            .column(("r", "project_id"))
            .expr(
                Expr::col(("r", "snapshot_id"))
                    .eq(snapshot)
                    .and(Expr::col(("r", "location_revision")).eq(self.location_revision))
                    .and(Expr::col(("r", "title")).eq(self.title.as_str())),
            )
            .expr(Expr::col(("m", "profile_id")).is_not_null())
            .from_as(RESTORES, "r")
            .join_as(
                JoinType::LeftJoin,
                MEMBERS,
                "m",
                Expr::col(("m", "project_id"))
                    .equals(("r", "project_id"))
                    .and(Expr::col(("m", "profile_id")).equals(("r", "restored_by"))),
            )
            .and_where(Expr::col(("r", "source_project_id")).eq(source))
            .and_where(Expr::col(("r", "restored_by")).eq(profile))
            .and_where(Expr::col(("r", "request_id")).eq(self.request_id))
            .build_sqlx(PostgresQueryBuilder);
        let receipt: Option<(Uuid, bool, bool)> = sqlx::query_as_with(AssertSqlSafe(sql), args)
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
        let location = Query::select()
            .expr(Func::cust("gen_random_uuid"))
            .expr(self.title.as_str())
            .column("location_id")
            .from("projects")
            .and_where(Expr::col("id").eq(source))
            .and_where(Expr::col("location_revision").eq(self.location_revision))
            .take();
        let (sql, args) = Query::insert()
            .into_table("projects")
            .columns(["id", "title", "location_id"])
            .select_from(location)
            .expect("the matching source supplies the fork ID, title and location")
            .returning(Returning::new().column("id"))
            .build_sqlx(PostgresQueryBuilder);
        let id: Uuid = sqlx::query_scalar_with(AssertSqlSafe(sql), args)
            .fetch_optional(&mut **tx)
            .await?
            .ok_or_else(|| conflict("The storage location changed. Refresh before restoring."))?;
        let (sql, args) = Query::insert()
            .into_table(MEMBERS)
            .columns(["project_id", "profile_id", "access"])
            .values_panic([Expr::val(id), Expr::val(profile), Expr::val("write")])
            .build_sqlx(PostgresQueryBuilder);
        sqlx::query_with(AssertSqlSafe(sql), args)
            .execute(&mut **tx)
            .await?;
        let (sql, args) = Query::insert()
            .into_table(RESTORES)
            .columns([
                "source_project_id",
                "snapshot_id",
                "location_revision",
                "restored_by",
                "request_id",
                "title",
                "project_id",
            ])
            .values_panic([
                Expr::val(source),
                Expr::val(snapshot),
                Expr::val(self.location_revision),
                Expr::val(profile),
                Expr::val(self.request_id),
                Expr::val(self.title.as_str()),
                Expr::val(id),
            ])
            .build_sqlx(PostgresQueryBuilder);
        sqlx::query_with(AssertSqlSafe(sql), args)
            .execute(&mut **tx)
            .await?;
        copy_snapshot_records(tx, snapshot, id, profile).await?;
        Ok(id)
    }
}

async fn copy_snapshot_records(
    tx: &mut PgTransaction<'_>,
    snapshot: Uuid,
    project: Uuid,
    profile: Uuid,
) -> Result<(), ApiError> {
    // PostgreSQL's writable CTEs share one set of materialized ID mappings
    // and let the whole copied graph satisfy its foreign keys in one statement.
    // ast-grep-ignore: owner-handwritten-query
    let imports = sqlx::query(include_str!("restore.sql"))
        .bind(snapshot)
        .bind(project)
        .bind(profile)
        .execute(&mut **tx)
        .await?;
    if imports.rows_affected() != 1 {
        return Err(ApiError::internal("restore Library import"));
    }
    Ok(())
}

pub(super) async fn copy(
    State(state): State<Library>,
    profile: Profile,
    path: SnapshotPath,
    body: Result<Json<Restore>, JsonRejection>,
) -> Result<(StatusCode, Json<Restored>), ApiError> {
    let Path((source, snapshot)) = path.map_err(|_rejection| ApiError::not_found())?;
    let mut tx = store::lock_writer(&state.pool, profile.0, source).await?;
    summary(&mut tx, source, snapshot).await?;
    let Json(mut request) =
        body.map_err(|_rejection| ApiError::invalid("Provide valid restore details."))?;
    request.title = label(
        &request.title,
        160,
        "Use a project title of 1 to 160 characters.",
    )?;
    if let Some(previous) = request.replay(&mut tx, source, snapshot, profile.0).await? {
        return Ok((StatusCode::OK, Json(previous)));
    }
    let lease = state.begin_transfer()?;
    let project_id = request.fork(&mut tx, source, snapshot, profile.0).await?;
    working::commit(&state, tx, project_id, Some(lease), None).await?;
    Ok((StatusCode::CREATED, Json(Restored { project_id })))
}
