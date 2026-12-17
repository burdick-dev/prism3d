use serde::Serialize;
use sha2::{Digest, Sha256};
use sqlx::types::Json;
use sqlx::{PgExecutor, PgPool, PgTransaction};
use uuid::Uuid;

use super::Import;
use super::presentation::{Details, Discovery, Embedded, filename_title};
use crate::three_mf::Manifest;

const SELECT: &str = "select library.id, library.title, library.source_url, library.creator,
    library.license, library.file_name, library.revision_id, embedded, discovery
    from project_library library left join project_revision_presentations
    using (revision_id)";

#[derive(Serialize, sqlx::FromRow)]
pub(super) struct Project {
    pub(super) id: Uuid,
    title: String,
    source_url: String,
    creator: Option<String>,
    license: Option<String>,
    pub(super) file_name: String,
    pub(super) revision_id: Uuid,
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
            if let Some(title) = legacy_title(embedded, &self.title, &self.file_name) {
                self.title = title.to_owned();
            }
            self.creator = self.creator.or_else(|| embedded.creator.clone());
            self.license = self.license.or_else(|| embedded.license.clone());
            self.details = Some(embedded.details());
        }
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
    pub file_name: String,
    pub manifest: Json<Manifest>,
    pub manifest_sha256: Vec<u8>,
}

pub(super) fn manifest_digest(manifest: &Manifest) -> Result<[u8; 32], serde_json::Error> {
    Ok(Sha256::digest(serde_json::to_vec(manifest)?).into())
}

pub(super) async fn list(pool: &PgPool, profile: Uuid) -> Result<Vec<Project>, sqlx::Error> {
    sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "{SELECT} where library.profile_id = $1 order by library.created_at desc, library.id"
    )))
    .bind(profile)
    .fetch_all(pool)
    .await
    .map(|projects| {
        projects
            .into_iter()
            .map(Project::with_presentation)
            .collect()
    })
}

pub(super) async fn get(
    pool: &PgPool,
    profile: Uuid,
    id: Uuid,
) -> Result<Option<Project>, sqlx::Error> {
    sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "{SELECT} where library.profile_id = $1 and library.id = $2"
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
        "{SELECT} where library.profile_id = $1 and importing_profile_id = $1 and import_id = $2"
    )))
    .bind(profile)
    .bind(import_id)
    .fetch_optional(db)
    .await
    .map(|project| project.map(Project::with_presentation))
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
    embedded: Embedded,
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
        discovery,
    } = import;
    let title = title
        .or_else(|| embedded.title.clone())
        .or_else(|| discovery.as_ref().and_then(|result| result.title.clone()))
        .unwrap_or_else(|| filename_title(&file_name));
    let project = Project {
        id: Uuid::new_v4(),
        title,
        source_url,
        creator,
        license,
        file_name,
        revision_id: Uuid::new_v4(),
        embedded: Some(Json(embedded)),
        discovery: discovery.map(Json),
        details: None,
        details_pending: false,
    };
    let file = insert_project(tx, profile, &project).await?;
    insert_revision(tx, profile, &project, file, manifest, digest).await?;
    sqlx::query(
        "insert into project_imports (profile_id, import_id, revision_id)
         values ($1, $2, $3)",
    )
    .bind(profile)
    .bind(import_id)
    .bind(project.revision_id)
    .execute(&mut **tx)
    .await?;
    sqlx::query(
        "insert into project_revision_presentations (revision_id, embedded, discovery)
         values ($1, $2, $3)",
    )
    .bind(project.revision_id)
    .bind(&project.embedded)
    .bind(&project.discovery)
    .execute(&mut **tx)
    .await?;
    Ok(project.with_presentation())
}

async fn insert_project(
    tx: &mut PgTransaction<'_>,
    profile: Uuid,
    project: &Project,
) -> Result<Uuid, sqlx::Error> {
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
    Ok(file)
}

async fn insert_revision(
    tx: &mut PgTransaction<'_>,
    profile: Uuid,
    project: &Project,
    file: Uuid,
    manifest: &Manifest,
    digest: [u8; 32],
) -> Result<(), sqlx::Error> {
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
    Ok(())
}

pub(super) async fn cache_presentation(
    pool: &PgPool,
    revision: Uuid,
    embedded: &Embedded,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "insert into project_revision_presentations (revision_id, embedded)
         values ($1, $2) on conflict (revision_id) do nothing",
    )
    .bind(revision)
    .bind(Json(embedded))
    .execute(pool)
    .await?;
    Ok(())
}
