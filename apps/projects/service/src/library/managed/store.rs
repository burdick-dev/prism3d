use std::collections::BTreeMap;

use prism3d_contracts::storage::objects_v1::{
    Content, LocationId, ObjectId, ObjectRef, ReleaseRequest, VERSION, WriteRequest,
};
use sqlx::{PgExecutor, PgPool, PgTransaction};
use uuid::Uuid;

use super::{BindError, Error, ManagedStorage};
use crate::three_mf::BlobKey;

pub(super) async fn bind(pool: &PgPool, storage: Option<&ManagedStorage>) -> Result<(), BindError> {
    let lineage = storage.map(|storage| storage.lineage);
    let mut tx = pool.begin().await?;
    lock_settings(&mut tx).await?;
    if let Some(lineage) = lineage {
        let legacy: bool = sqlx::query_scalar(
            "select not exists (select from project_managed_storage)
                and exists (select from project_storage_locations)",
        )
        .fetch_one(&mut *tx)
        .await?;
        if legacy {
            return Err(BindError::LegacyLibrary);
        }
        sqlx::query(
            "insert into project_managed_storage (lineage,contract_version)
             values ($1,$2) on conflict (singleton) do nothing",
        )
        .bind(lineage)
        .bind(i32::from(VERSION))
        .execute(&mut *tx)
        .await?;
    }
    let saved: Option<(Uuid, i32)> =
        sqlx::query_as("select lineage,contract_version from project_managed_storage")
            .fetch_optional(&mut *tx)
            .await?;
    if saved != lineage.map(|id| (id, i32::from(VERSION))) {
        return Err(BindError::History);
    }
    if let Some((id, name)) = storage.and_then(|storage| storage.initial.as_ref()) {
        select_initial(&mut tx, (*id).into(), name).await?;
    }
    tx.commit().await?;
    Ok(())
}

async fn select_initial(
    tx: &mut PgTransaction<'_>,
    initial: Uuid,
    name: &str,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "insert into project_storage_locations (id,name,kind)
         select $1,$2,'managed'
         where exists (select from project_storage_settings where singleton and default_id is null)
         on conflict (id) do nothing",
    )
    .bind(initial)
    .bind(name)
    .execute(&mut **tx)
    .await?;
    sqlx::query(
        "update project_storage_settings set default_id=$1, revision=gen_random_uuid()
         where singleton and default_id is null",
    )
    .bind(initial)
    .execute(&mut **tx)
    .await?;
    Ok(())
}

async fn lock_settings(tx: &mut PgTransaction<'_>) -> Result<(), sqlx::Error> {
    sqlx::query("select singleton from project_storage_settings where singleton for update")
        .execute(&mut **tx)
        .await?;
    Ok(())
}

pub(super) struct Intent {
    pub request: WriteRequest,
    pub object: Option<ObjectId>,
}

pub(super) async fn claim(
    pool: &PgPool,
    location: LocationId,
    content: Content,
) -> Result<Intent, Error> {
    let size = i64::try_from(content.bytes)?;
    let (write, object): (Uuid, Option<Uuid>) = sqlx::query_as(
        "insert into project_managed_objects as saved (location_id,digest,size)
         values ($1,$2,$3)
         on conflict (location_id,digest) do update set size=excluded.size
         where saved.size=excluded.size returning write_id,object_id",
    )
    .bind(Uuid::from(location))
    .bind(content.sha256.as_slice())
    .bind(size)
    .fetch_optional(pool)
    .await?
    .ok_or(Error::Evidence)?;
    Ok(Intent {
        request: WriteRequest {
            id: write.into(),
            location,
            content,
        },
        object: object.map(Into::into),
    })
}

pub(super) async fn finish(
    pool: &PgPool,
    request: WriteRequest,
    object: ObjectId,
) -> Result<(), Error> {
    let rows = sqlx::query(
        "update project_managed_objects set object_id=$1
         where write_id=$2 and (object_id is null or object_id=$1)",
    )
    .bind(Uuid::from(object))
    .bind(Uuid::from(request.id))
    .execute(pool)
    .await?
    .rows_affected();
    if rows != 1 {
        return Err(Error::Evidence);
    }
    Ok(())
}

pub(super) async fn reference(
    db: impl PgExecutor<'_>,
    location: LocationId,
    sha256: [u8; 32],
) -> Result<ObjectRef, Error> {
    let (size, object): (i64, Uuid) = sqlx::query_as(
        "select size, object_id from project_managed_objects
         where location_id=$1 and digest=$2 and object_id is not null",
    )
    .bind(Uuid::from(location))
    .bind(sha256.as_slice())
    .fetch_optional(db)
    .await?
    .ok_or(Error::Evidence)?;
    let bytes = u64::try_from(size)?;
    Ok(ObjectRef {
        object: object.into(),
        content: Content { bytes, sha256 },
    })
}

pub(super) async fn queue_release(
    tx: &mut PgTransaction<'_>,
    location: Uuid,
    keys: impl IntoIterator<Item = BlobKey>,
) -> Result<(), Error> {
    let digests: Vec<_> = keys.into_iter().map(|key| key.bytes().to_vec()).collect();
    sqlx::query(
        "with unlinked as (
            delete from project_managed_objects
            where location_id=$1 and digest=any($2) and object_id is not null
            returning object_id,digest,size
         ) insert into project_managed_releases (object_id,digest,size)
           select object_id,digest,size from unlinked",
    )
    .bind(location)
    .bind(digests)
    .execute(&mut **tx)
    .await?;
    Ok(())
}

pub(super) async fn parts(
    pool: &PgPool,
    location: LocationId,
    keys: &[BlobKey],
) -> Result<BTreeMap<[u8; 32], ObjectRef>, Error> {
    let digests: Vec<_> = keys.iter().map(|key| key.bytes().to_vec()).collect();
    let rows: Vec<(Vec<u8>, i64, Uuid)> = sqlx::query_as(
        "select digest,size,object_id from project_managed_objects
         where location_id=$1 and digest=any($2) and object_id is not null",
    )
    .bind(Uuid::from(location))
    .bind(digests)
    .fetch_all(pool)
    .await?;
    rows.into_iter()
        .map(|(digest, size, object)| {
            let content = stored_content(digest, size)?;
            Ok((
                content.sha256,
                ObjectRef {
                    object: object.into(),
                    content,
                },
            ))
        })
        .collect()
}

pub(super) async fn releases(pool: &PgPool) -> Result<Vec<ReleaseRequest>, Error> {
    let entries: Vec<(Uuid, Uuid, Vec<u8>, i64)> = sqlx::query_as(
        "select id,object_id,digest,size from project_managed_releases
         order by last_attempt_at nulls first,id limit 128",
    )
    .fetch_all(pool)
    .await?;
    entries
        .into_iter()
        .map(|(id, object, digest, size)| {
            Ok(ReleaseRequest {
                id: id.into(),
                reference: ObjectRef {
                    object: object.into(),
                    content: stored_content(digest, size)?,
                },
            })
        })
        .collect()
}

fn stored_content(digest: Vec<u8>, size: i64) -> Result<Content, Error> {
    Ok(Content {
        bytes: u64::try_from(size)?,
        sha256: digest
            .try_into()
            .map_err(|digest: Vec<u8>| Error::DigestLength(digest.len()))?,
    })
}

pub(super) async fn record_replay(
    pool: &PgPool,
    confirmed: &[Uuid],
    failed: &[Uuid],
) -> Result<(), Error> {
    sqlx::query(
        "with confirmed as (delete from project_managed_releases where id=any($1))
         update project_managed_releases set last_attempt_at=now() where id=any($2)",
    )
    .bind(confirmed)
    .bind(failed)
    .execute(pool)
    .await?;
    Ok(())
}
