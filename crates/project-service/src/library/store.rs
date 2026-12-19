use serde::Serialize;
use sha2::{Digest, Sha256};
use sqlx::types::Json;
use sqlx::{PgExecutor, PgPool, PgTransaction};
use uuid::Uuid;

use super::Import;
use super::original::Original;
use super::presentation::{Details, Discovery, Embedded, filename_title};
use crate::three_mf::Manifest;

const SELECT: &str = "select library.id, library.title, library.source_url, library.creator,
    library.license, library.file_name, file.kind, library.revision_id, embedded, discovery,
    case when revision.origin in ('own_design','attributed_import') then revision.file_id end as file_id,
    library.location_id, library.location_name, library.location_revision, library.can_move,
    revision.original, exists(select from project_snapshot_restores where project_id=library.id) as restored,
    (select count(*) from project_files f where f.project_id = library.id) as file_count
    from project_library library left join project_revision_presentations
    using (revision_id)
    join project_file_revisions revision on revision.id = library.revision_id
    join project_files file on file.id=revision.file_id";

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
    let lock = if lock { "for update" } else { "" };
    sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "select p.location_id, p.location_revision from projects p
         join project_members member on member.project_id = p.id
         where p.id = $1 and member.profile_id = $2 and member.access = 'write' {lock}"
    )))
    .bind(id)
    .bind(profile)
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

pub(super) async fn get<'a>(
    db: impl PgExecutor<'a>,
    profile: Uuid,
    id: Uuid,
) -> Result<Option<Project>, sqlx::Error> {
    sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "{SELECT} where library.profile_id = $1 and library.id = $2"
    )))
    .bind(profile)
    .bind(id)
    .fetch_optional(db)
    .await
}

pub(super) async fn receipt<'a>(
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
        "select p.location_id, coalesce(r.original->>'file_name',f.file_name) as file_name,
                r.manifest, r.manifest_sha256, r.original
         from projects p join project_members member on member.project_id=p.id
         join project_files f on f.project_id=p.id
         join project_file_revisions r on r.file_id=f.id
         where member.profile_id = $1 and p.id = $2 and r.id = $3",
    )
    .bind(profile)
    .bind(id)
    .bind(revision)
    .fetch_optional(pool)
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
    let location_name =
        sqlx::query_scalar("select name from project_storage_locations where id=$1")
            .bind(location_id)
            .fetch_one(&mut **tx)
            .await?;
    let Import {
        mode,
        method: _,
        import_id,
        location_id: _,
        title,
        source_url,
        creator,
        license,
        file_name,
        discovery,
    } = upload;
    let title = title
        .or_else(|| embedded.as_ref().and_then(|info| info.title.clone()))
        .or_else(|| discovery.as_ref().and_then(|result| result.title.clone()))
        .unwrap_or_else(|| filename_title(&file_name));
    let file = Uuid::new_v4();
    let project = Project {
        id: Uuid::new_v4(),
        location_id,
        location_revision: Uuid::new_v4(),
        location_name,
        can_move: true,
        restored: false,
        title,
        source_url,
        creator,
        license,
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
    insert_project(tx, profile, &project, file).await?;
    insert_revision(tx, profile, &project, file, manifest, mode.origin()).await?;
    sqlx::query(
        "insert into project_imports (profile_id, import_id, revision_id, intent_sha256)
         values ($1, $2, $3, $4)",
    )
    .bind(profile)
    .bind(import_id)
    .bind(project.revision_id)
    .bind(intent)
    .execute(&mut **tx)
    .await?;
    if project.embedded.is_some() {
        sqlx::query(
            "insert into project_revision_presentations (revision_id, embedded, discovery)
             values ($1, $2, $3)",
        )
        .bind(project.revision_id)
        .bind(&project.embedded)
        .bind(&project.discovery)
        .execute(&mut **tx)
        .await?;
    }
    Ok(project.with_presentation())
}

async fn insert_project(
    tx: &mut PgTransaction<'_>,
    profile: Uuid,
    project: &Project,
    file: Uuid,
) -> Result<(), sqlx::Error> {
    let model = Uuid::new_v4();
    sqlx::query(
        "insert into projects (id, title, location_id, location_revision) values ($1, $2, $3, $4)",
    )
    .bind(project.id)
    .bind(&project.title)
    .bind(project.location_id)
    .bind(project.location_revision)
    .execute(&mut **tx)
    .await?;
    sqlx::query(
        "insert into project_members (project_id, profile_id, access) values ($1, $2, 'write')",
    )
    .bind(project.id)
    .bind(profile)
    .execute(&mut **tx)
    .await?;
    sqlx::query("insert into project_models (id, project_id, name) values ($1, $2, 'Model 1')")
        .bind(model)
        .bind(project.id)
        .execute(&mut **tx)
        .await?;
    sqlx::query(
        "insert into project_files (id, model_id, kind, file_name, project_id)
         values ($1, $2, $3, $4, $5)",
    )
    .bind(file)
    .bind(model)
    .bind(&project.kind)
    .bind(&project.file_name)
    .bind(project.id)
    .execute(&mut **tx)
    .await?;
    Ok(())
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
        .map_err(|_| super::ApiError::internal("hash manifest"))?;
    sqlx::query(
        "insert into project_file_revisions
         (id, file_id, saved_by, origin, source_url, creator, license, manifest, manifest_sha256, original)
         values ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10)",
    )
    .bind(project.revision_id)
    .bind(file)
    .bind(profile)
    .bind(origin)
    .bind(&project.source_url)
    .bind(&project.creator)
    .bind(&project.license)
    .bind(manifest.map(Json))
    .bind(digest.as_ref().map(|hash| hash.as_slice()))
    .bind(&project.original)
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
