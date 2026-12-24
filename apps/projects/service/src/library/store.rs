mod creation;
mod listing;

pub(super) use creation::{anchor, create_private, initial_file};
pub(super) use listing::{get, list, receipt};

use sea_query::extension::postgres::PgExpr;
use sea_query::{
    Expr, ExprTrait, Func, JoinType, LockType, OnConflict, PostgresQueryBuilder, Query,
};
use sea_query_sqlx::SqlxBinder;
use serde::Serialize;
use sha2::{Digest, Sha256};
use sqlx::types::Json;
use sqlx::{AssertSqlSafe, PgExecutor, PgPool, PgTransaction};
use uuid::Uuid;

use super::Import;
use super::original::Original;
use super::presentation::{Details, Discovery, Embedded, filename_title};
use crate::three_mf::Manifest;

pub(super) async fn snapshot(pool: &PgPool) -> Result<PgTransaction<'static>, sqlx::Error> {
    let mut tx = pool.begin().await?;
    // PostgreSQL requires the isolation level and access mode before the first read.
    // ast-grep-ignore: owner-handwritten-query
    sqlx::query("set transaction isolation level repeatable read, read only")
        .execute(&mut *tx)
        .await?;
    Ok(tx)
}

// An absent value is SQL NULL, not a JSON null document.
pub(super) fn json_value<T: Serialize>(
    value: Option<T>,
) -> Result<Option<serde_json::Value>, sqlx::Error> {
    value
        .map(serde_json::to_value)
        .transpose()
        .map_err(|error| sqlx::Error::Encode(Box::new(error)))
}

pub(super) fn revision_file_name(revision: &'static str, file: &'static str) -> Expr {
    Func::coalesce([
        Expr::col((revision, "original")).cast_json_field("file_name"),
        Expr::col((file, "file_name")),
    ])
    .into()
}

pub(super) fn is_not_distinct_from(left: Expr, right: impl Into<Expr>) -> Expr {
    Expr::cust_with_exprs("($1 IS NOT DISTINCT FROM $2)", [left, right.into()])
}

fn is_print(kind: &str) -> bool {
    kind == "print"
}

#[derive(Serialize, sqlx::FromRow)]
pub(super) struct Project {
    pub(super) id: Uuid,
    pub(super) location_id: Uuid,
    pub(super) location_revision: Uuid,
    location_name: String,
    pub(super) can_move: bool,
    #[serde(skip)]
    restored: bool,
    pub(super) title: String,
    pub(super) source_url: Option<String>,
    #[serde(skip_serializing_if = "is_print")]
    pub(super) kind: String,
    pub(super) creator: Option<String>,
    pub(super) license: Option<String>,
    #[serde(skip)]
    license_url: Option<String>,
    pub(super) file_name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) file_id: Option<Uuid>,
    file_count: i64,
    pub(super) revision_id: Uuid,
    #[serde(skip_serializing_if = "Option::is_none")]
    original: Option<Json<Original>>,
    #[serde(skip)]
    pub(super) embedded: Option<Json<Embedded>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    discovery: Option<Json<Discovery>>,
    #[sqlx(skip)]
    #[serde(skip_serializing_if = "Option::is_none")]
    details: Option<Details>,
    #[sqlx(skip)]
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub(super) details_pending: bool,
}

impl Project {
    pub(super) fn with_presentation(mut self) -> Self {
        if let Some(Json(embedded)) = &self.embedded {
            // Even a title matching the old filename stem is explicit on a restore.
            if !self.restored
                && let Some(title) = legacy_title(embedded, &self.title, &self.file_name)
            {
                self.title = title.to_owned();
            }
            self.creator = self.creator.or_else(|| embedded.creator.clone());
            self.license = self.license.or_else(|| embedded.license.clone());
            self.details = Some(embedded.details());
        }
        // Only the summary uses the URL as a fallback. Preserve the separate
        // text and URL claims on the initial revision.
        self.license = self.license.or(self.license_url.take());
        self
    }
}

fn legacy_title<'a>(embedded: &'a Embedded, title: &str, file_name: &str) -> Option<&'a str> {
    if embedded.legacy && title == filename_title(file_name) {
        return embedded.title.as_deref();
    }
    None
}

#[derive(sqlx::FromRow)]
pub(super) struct Revision {
    pub location_id: Uuid,
    pub file_name: String,
    pub original: Option<Json<Original>>,
    pub manifest: Option<Json<Manifest>>,
    pub manifest_sha256: Option<Vec<u8>>,
}

pub(super) fn manifest_digest(manifest: &Manifest) -> Result<[u8; 32], serde_json::Error> {
    Ok(Sha256::digest(serde_json::to_vec(manifest)?).into())
}

pub(super) fn verify_manifest(
    manifest: Option<&Manifest>,
    digest: Option<&[u8]>,
) -> Result<(), super::ApiError> {
    match (manifest, digest) {
        (None, None) => Ok(()),
        (Some(parts), Some(expected))
            if manifest_digest(parts).is_ok_and(|hash| hash == expected) =>
        {
            Ok(())
        }
        _ => Err(super::ApiError::storage("verify manifest")),
    }
}

/// Serialize publication with a move only after the storage I/O finishes.
pub(super) async fn writer_location<'a>(
    db: impl PgExecutor<'a>,
    profile: Uuid,
    id: Uuid,
    lock: bool,
) -> Result<(Uuid, Uuid), super::ApiError> {
    let mut query = Query::select();
    query
        .columns([("p", "location_id"), ("p", "location_revision")])
        .from_as("projects", "p")
        .join_as(
            JoinType::InnerJoin,
            "project_members",
            "member",
            Expr::col(("member", "project_id")).equals(("p", "id")),
        )
        .and_where(Expr::col(("p", "id")).eq(id))
        .and_where(Expr::col(("member", "profile_id")).eq(profile))
        .and_where(Expr::col(("member", "access")).eq("write"));
    if lock {
        query.lock(LockType::Update);
    }
    let (sql, args) = query.build_sqlx(PostgresQueryBuilder);
    sqlx::query_as_with(AssertSqlSafe(sql), args)
        .fetch_optional(db)
        .await?
        .ok_or_else(super::ApiError::not_found)
}

/// Short metadata writes use the same project and membership locks as
/// revision publication and location switches. Do not hold across storage I/O.
pub(super) async fn lock_writer(
    pool: &PgPool,
    profile: Uuid,
    project: Uuid,
) -> Result<PgTransaction<'static>, super::ApiError> {
    let mut tx = pool.begin().await?;
    writer_location(&mut *tx, profile, project, true).await?;
    Ok(tx)
}

pub(super) async fn revision<'a>(
    db: impl PgExecutor<'a>,
    profile: Uuid,
    id: Uuid,
    revision: Uuid,
) -> Result<Option<Revision>, sqlx::Error> {
    let (sql, args) = Query::select()
        .columns([
            ("p", "location_id"),
            ("r", "manifest"),
            ("r", "manifest_sha256"),
            ("r", "original"),
        ])
        .expr_as(revision_file_name("r", "f"), "file_name")
        .from_as("projects", "p")
        .join_as(
            JoinType::InnerJoin,
            "project_members",
            "member",
            Expr::col(("member", "project_id")).equals(("p", "id")),
        )
        .join_as(
            JoinType::InnerJoin,
            "project_files",
            "f",
            Expr::col(("f", "project_id")).equals(("p", "id")),
        )
        .join_as(
            JoinType::InnerJoin,
            "project_file_revisions",
            "r",
            Expr::col(("r", "file_id")).equals(("f", "id")),
        )
        .and_where(Expr::col(("member", "profile_id")).eq(profile))
        .and_where(Expr::col(("p", "id")).eq(id))
        .and_where(Expr::col(("r", "id")).eq(revision))
        .build_sqlx(PostgresQueryBuilder);
    sqlx::query_as_with(AssertSqlSafe(sql), args)
        .fetch_optional(db)
        .await
}

pub(super) struct FirstFile<'a> {
    pub upload: Import,
    pub embedded: Option<Embedded>,
    pub staged: &'a super::original::StagedFile,
    pub intent: Option<&'a [u8]>,
}

/// Call only after all blobs have been stored, under the storage settings row lock.
pub(super) async fn insert(
    tx: &mut PgTransaction<'_>,
    profile: Uuid,
    input: FirstFile<'_>,
    location_id: Uuid,
) -> Result<Project, super::ApiError> {
    let FirstFile {
        upload,
        embedded,
        staged,
        intent,
    } = input;
    let manifest = staged.parts.as_ref().map(|p| p.manifest());
    let (sql, args) = Query::select()
        .column("name")
        .from("project_storage_locations")
        .and_where(Expr::col("id").eq(location_id))
        .build_sqlx(PostgresQueryBuilder);
    let location_name = sqlx::query_scalar_with(AssertSqlSafe(sql), args)
        .fetch_one(&mut **tx)
        .await?;
    let Import {
        mode,
        import_id,
        title,
        source_url,
        creator,
        license,
        file_name,
        discovery,
        ..
    } = upload;
    let title = title
        .or_else(|| embedded.as_ref().and_then(|info| info.title.clone()))
        .or_else(|| discovery.as_ref().and_then(|result| result.title.clone()))
        .unwrap_or_else(|| filename_title(&file_name));
    let (id, location_revision) = create_private(tx, profile, &title, location_id).await?;
    let (_, file) = initial_file(tx, id, "Model 1", &file_name).await?;
    let project = Project {
        id,
        location_id,
        location_revision,
        location_name,
        can_move: true,
        restored: false,
        title,
        source_url,
        creator,
        license,
        license_url: None,
        kind: super::files::kind(&file_name).to_owned(),
        file_name,
        file_id: (mode != super::intake::Mode::Listing).then_some(file),
        file_count: 1,
        revision_id: Uuid::new_v4(),
        original: Some(Json(staged.original.clone())),
        embedded: embedded.map(Json),
        discovery: discovery.map(Json),
        details: None,
        details_pending: false,
    };
    insert_revision(tx, profile, &project, file, manifest, mode.origin()).await?;
    let presentation = project
        .embedded
        .as_deref()
        .map(|info| (info, project.discovery.as_deref()));
    anchor(
        tx,
        profile,
        import_id,
        project.revision_id,
        intent,
        presentation,
    )
    .await?;
    Ok(project.with_presentation())
}

async fn insert_revision(
    tx: &mut PgTransaction<'_>,
    profile: Uuid,
    project: &Project,
    file: Uuid,
    manifest: Option<&Manifest>,
    origin: &str,
) -> Result<(), super::ApiError> {
    let digest = manifest
        .map(manifest_digest)
        .transpose()
        .map_err(super::ApiError::internal_cause("hash manifest"))?;
    let (sql, args) = Query::insert()
        .into_table("project_file_revisions")
        .columns([
            "id",
            "file_id",
            "saved_by",
            "origin",
            "source_url",
            "creator",
            "license",
            "manifest",
            "manifest_sha256",
            "original",
        ])
        .values_panic([
            Expr::val(project.revision_id),
            Expr::val(file),
            Expr::val(profile),
            Expr::val(origin),
            Expr::val(project.source_url.as_deref()),
            Expr::val(project.creator.as_deref()),
            Expr::val(project.license.as_deref()),
            Expr::val(json_value(manifest)?),
            Expr::val(digest.map(|hash| hash.to_vec())),
            Expr::val(json_value(project.original.as_deref())?),
        ])
        .build_sqlx(PostgresQueryBuilder);
    sqlx::query_with(AssertSqlSafe(sql), args)
        .execute(&mut **tx)
        .await?;
    Ok(())
}

pub(super) async fn cache_presentation(
    pool: &PgPool,
    revision: Uuid,
    embedded: &Embedded,
) -> Result<(), sqlx::Error> {
    let (sql, args) = Query::insert()
        .into_table("project_revision_presentations")
        .columns(["revision_id", "embedded"])
        .values_panic([Expr::val(revision), Expr::val(json_value(Some(embedded))?)])
        .on_conflict(OnConflict::column("revision_id").do_nothing().to_owned())
        .build_sqlx(PostgresQueryBuilder);
    sqlx::query_with(AssertSqlSafe(sql), args)
        .execute(pool)
        .await?;
    Ok(())
}
