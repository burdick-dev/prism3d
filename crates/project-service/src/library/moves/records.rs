use futures_util::TryStreamExt;
use futures_util::stream::BoxStream;
use sqlx::types::Json;
use sqlx::{AssertSqlSafe, PgTransaction};
use uuid::Uuid;

use super::{ApiError, changed, store};
use crate::library::original::Original;
use crate::three_mf::Manifest;

pub(super) async fn writer_location(
    tx: &mut PgTransaction<'_>,
    profile: Uuid,
    id: Uuid,
    lock: bool,
) -> Result<(Uuid, Uuid), ApiError> {
    let lock = if lock { "for update" } else { "" };
    sqlx::query_as(AssertSqlSafe(format!(
        "select p.location_id, p.location_revision from projects p
         join project_members member on member.project_id = p.id
         where p.id = $1 and member.profile_id = $2 and member.access = 'write' {lock}"
    )))
    .bind(id)
    .bind(profile)
    .fetch_optional(&mut **tx)
    .await?
    .ok_or_else(ApiError::not_found)
}

#[derive(PartialEq, sqlx::FromRow)]
pub(super) struct Key {
    id: Uuid,
    file_id: Uuid,
    manifest_sha256: Vec<u8>,
    pub(super) original: Option<Json<Original>>,
}

#[derive(sqlx::FromRow)]
pub(super) struct Revision {
    #[sqlx(flatten)]
    key: Key,
    manifest: Json<Manifest>,
}

impl Revision {
    pub(super) fn checked(self) -> Result<(Key, Manifest), ApiError> {
        if !store::manifest_digest(&self.manifest)
            .is_ok_and(|digest| digest.as_slice() == self.key.manifest_sha256)
        {
            return Err(ApiError::storage("verify moved manifest"));
        }
        Ok((self.key, self.manifest.0))
    }
}

// The Library view starts at import receipts. Later saves can have no receipt.
pub(super) fn revisions<'a>(
    tx: &'a mut PgTransaction<'_>,
    project: Uuid,
    lock: bool,
) -> BoxStream<'a, Result<Revision, sqlx::Error>> {
    let lock = if lock { "for update of r" } else { "" };
    sqlx::query_as(AssertSqlSafe(format!(
        "select r.id, r.file_id, r.manifest_sha256, r.manifest, r.original
         from project_models m join project_files f on f.model_id = m.id
         join project_file_revisions r on r.file_id = f.id
         where m.project_id = $1 order by r.id {lock}"
    )))
    .bind(project)
    .fetch(&mut **tx)
}

pub(super) async fn switch(
    tx: &mut PgTransaction<'_>,
    project: Uuid,
    destination: Uuid,
    copied: &[Key],
) -> Result<(), ApiError> {
    // The project and writer are already locked. Lock each FK parent before
    // reading its children in a fresh statement, so even inserts that were
    // in flight when the lock was taken are visible to the comparison.
    sqlx::query("select id from project_models where project_id = $1 order by id for update")
        .bind(project)
        .execute(&mut **tx)
        .await?;
    sqlx::query(
        "select f.id from project_files f join project_models m on m.id = f.model_id
         where m.project_id = $1 order by f.id for update of f",
    )
    .bind(project)
    .execute(&mut **tx)
    .await?;
    verify_history(tx, project, copied).await?;
    sqlx::query(
        "update projects set location_id = $2, location_revision = gen_random_uuid()
         where id = $1",
    )
    .bind(project)
    .bind(destination)
    .execute(&mut **tx)
    .await?;
    Ok(())
}

async fn verify_history(
    tx: &mut PgTransaction<'_>,
    project: Uuid,
    copied: &[Key],
) -> Result<(), ApiError> {
    let mut current = revisions(tx, project, true);
    for expected in copied {
        let revision = current.try_next().await?.ok_or_else(changed)?;
        let (key, _) = revision.checked().map_err(|_| changed())?;
        if key != *expected {
            return Err(changed());
        }
    }
    if current.try_next().await?.is_some() {
        return Err(changed());
    }
    Ok(())
}
