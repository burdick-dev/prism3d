use futures_util::TryStreamExt;
use futures_util::stream::BoxStream;
use sqlx::types::Json;
use sqlx::{AssertSqlSafe, PgTransaction};
use uuid::Uuid;

use super::{ApiError, changed, store};
use crate::library::original::Original;
use crate::three_mf::Manifest;

#[derive(PartialEq, sqlx::FromRow)]
pub(super) struct Key {
    id: Uuid,
    file_id: Uuid,
    manifest_sha256: Option<Vec<u8>>,
    pub(super) original: Option<Json<Original>>,
}

#[derive(sqlx::FromRow)]
pub(super) struct Revision {
    #[sqlx(flatten)]
    key: Key,
    manifest: Option<Json<Manifest>>,
}

impl Revision {
    pub(super) fn checked(self) -> Result<(Key, Option<Manifest>), ApiError> {
        let manifest = self.manifest.map(|value| value.0);
        store::verify_manifest(manifest.as_ref(), self.key.manifest_sha256.as_deref())?;
        Ok((self.key, manifest))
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
         from project_files f
         join project_file_revisions r on r.file_id = f.id
         where f.project_id = $1 order by r.id {lock}"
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
    sqlx::query("select id from project_files where project_id = $1 order by id for update")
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
