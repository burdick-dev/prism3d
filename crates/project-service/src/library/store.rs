use serde::Serialize;
use sha2::{Digest, Sha256};
use sqlx::types::Json;
use sqlx::{PgExecutor, PgPool, PgTransaction};
use uuid::Uuid;

use super::Import;
use crate::three_mf::Manifest;

const COLUMNS: &str = "id, title, source_url, creator, license, file_name, revision_id";

#[derive(Serialize, sqlx::FromRow)]
pub(super) struct Project {
    id: Uuid,
    title: String,
    source_url: String,
    creator: Option<String>,
    license: Option<String>,
    file_name: String,
    revision_id: Uuid,
}

#[derive(sqlx::FromRow)]
pub(super) struct Revision {
    pub file_name: String,
    pub manifest: Json<Manifest>,
    pub manifest_sha256: Vec<u8>,
}

pub(super) fn manifest_digest(manifest: &Manifest) -> Result<[u8; 32], serde_json::Error> {
    Ok(Sha256::digest(serde_json::to_vec(manifest)?).into())
}

pub(super) async fn list(pool: &PgPool, profile: Uuid) -> Result<Vec<Project>, sqlx::Error> {
    sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "select {COLUMNS} from project_library where profile_id = $1
         order by created_at desc, id"
    )))
    .bind(profile)
    .fetch_all(pool)
    .await
}

pub(super) async fn get(
    pool: &PgPool,
    profile: Uuid,
    id: Uuid,
) -> Result<Option<Project>, sqlx::Error> {
    sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "select {COLUMNS} from project_library where profile_id = $1 and id = $2"
    )))
    .bind(profile)
    .bind(id)
    .fetch_optional(pool)
    .await
}

pub(super) async fn replay<'a>(
    db: impl PgExecutor<'a>,
    profile: Uuid,
    import_id: Uuid,
) -> Result<Option<Project>, sqlx::Error> {
    sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "select {COLUMNS} from project_library
         where profile_id = $1 and importing_profile_id = $1 and import_id = $2"
    )))
    .bind(profile)
    .bind(import_id)
    .fetch_optional(db)
    .await
}

pub(super) async fn revision(
    pool: &PgPool,
    profile: Uuid,
    id: Uuid,
    revision: Uuid,
) -> Result<Option<Revision>, sqlx::Error> {
    sqlx::query_as(
        "select file_name, manifest, manifest_sha256 from project_library
         where profile_id = $1 and id = $2 and revision_id = $3",
    )
    .bind(profile)
    .bind(id)
    .bind(revision)
    .fetch_optional(pool)
    .await
}

/// Call only after all blobs have been stored, under the storage settings row lock.
pub(super) async fn insert(
    tx: &mut PgTransaction<'_>,
    profile: Uuid,
    import: Import,
    manifest: &Manifest,
    digest: [u8; 32],
) -> Result<Project, sqlx::Error> {
    let Import {
        import_id,
        title,
        source_url,
        creator,
        license,
        file_name,
    } = import;
    let project = Project {
        id: Uuid::new_v4(),
        title,
        source_url,
        creator,
        license,
        file_name,
        revision_id: Uuid::new_v4(),
    };
    let model = Uuid::new_v4();
    let file = Uuid::new_v4();
    sqlx::query("insert into projects (id, title) values ($1, $2)")
        .bind(project.id)
        .bind(&project.title)
        .execute(&mut **tx)
        .await?;
    sqlx::query(
        "insert into project_members (project_id, profile_id, access) values ($1, $2, 'write')",
    )
    .bind(project.id)
    .bind(profile)
    .execute(&mut **tx)
    .await?;
    sqlx::query("insert into project_models (id, project_id) values ($1, $2)")
        .bind(model)
        .bind(project.id)
        .execute(&mut **tx)
        .await?;
    sqlx::query(
        "insert into project_files (id, model_id, kind, file_name) values ($1, $2, 'print', $3)",
    )
    .bind(file)
    .bind(model)
    .bind(&project.file_name)
    .execute(&mut **tx)
    .await?;
    sqlx::query(
        "insert into project_file_revisions
         (id, file_id, saved_by, origin, source_url, creator, license, manifest, manifest_sha256)
         values ($1, $2, $3, 'manual_import', $4, $5, $6, $7, $8)",
    )
    .bind(project.revision_id)
    .bind(file)
    .bind(profile)
    .bind(&project.source_url)
    .bind(&project.creator)
    .bind(&project.license)
    .bind(Json(manifest))
    .bind(digest.as_slice())
    .execute(&mut **tx)
    .await?;
    sqlx::query(
        "insert into project_imports (profile_id, import_id, revision_id)
         values ($1, $2, $3)",
    )
    .bind(profile)
    .bind(import_id)
    .bind(project.revision_id)
    .execute(&mut **tx)
    .await?;
    Ok(project)
}
