use sqlx::{PgExecutor, PgPool, PgTransaction};
use uuid::Uuid;

use super::{ApiError, Destination, Storage, conflict};

#[derive(sqlx::FromRow)]
pub(super) struct Location {
    pub id: Uuid,
    pub name: String,
    pub kind: String,
    pub root: Option<String>,
    pub root_id: Option<Uuid>,
    pub bound_destination: Option<Vec<u8>>,
    pub endpoint: Option<String>,
    pub bucket: Option<String>,
    pub region: Option<String>,
    pub credentials: Option<Vec<u8>>,
    pub in_use: bool,
}

impl Location {
    pub fn external(&self) -> Option<Destination> {
        Some(Destination {
            endpoint: self.endpoint.clone(),
            bucket: self.bucket.clone()?,
            region: self.region.clone()?,
        })
    }
}

#[derive(sqlx::FromRow)]
pub(in crate::library) struct Snapshot {
    pub revision: Uuid,
    pub default_id: Option<Uuid>,
}

pub(super) struct Registry {
    pub settings: Snapshot,
    pub locations: Vec<Location>,
}

impl Registry {
    pub fn find(&self, id: Uuid) -> Result<&Location, ApiError> {
        self.locations
            .iter()
            .find(|location| location.id == id)
            .ok_or_else(conflict)
    }
}

pub(super) async fn read(pool: &PgPool) -> Result<Registry, sqlx::Error> {
    let mut tx = pool.begin().await?;
    let settings = sqlx::query_as(
        "select revision, default_id from project_storage_settings where singleton for share",
    )
    .fetch_one(&mut *tx)
    .await?;
    let locations = sqlx::query_as(
        "select l.*, exists(select from project_location_references where location_id=l.id) as in_use
         from project_storage_locations l order by created_at, id",
    )
    .fetch_all(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(Registry {
        settings,
        locations,
    })
}

pub(super) async fn location<'a>(db: impl PgExecutor<'a>, id: Uuid) -> Result<Location, ApiError> {
    sqlx::query_as(
        "select l.*, exists(select from project_location_references where location_id=l.id) as in_use
         from project_storage_locations l where id=$1",
    )
    .bind(id)
    .fetch_optional(db)
    .await?
    .ok_or_else(conflict)
}

pub(in crate::library) async fn lock(tx: &mut PgTransaction<'_>) -> Result<Snapshot, sqlx::Error> {
    sqlx::query_as(
        "select revision, default_id from project_storage_settings where singleton for update",
    )
    .fetch_one(&mut **tx)
    .await
}

/// Replace the singleton settings under lock. Connections live in the separate
/// location rows; an edit must publish their changes and the new revision together.
pub(super) async fn replace(
    tx: &mut PgTransaction<'_>,
    snapshot: &Snapshot,
) -> Result<(), sqlx::Error> {
    sqlx::query("update project_storage_settings set revision=$1, default_id=$2 where singleton")
        .bind(snapshot.revision)
        .bind(snapshot.default_id)
        .execute(&mut **tx)
        .await?;
    Ok(())
}

pub(in crate::library) async fn default_id(tx: &mut PgTransaction<'_>) -> Result<Uuid, ApiError> {
    sqlx::query_scalar::<_, Option<Uuid>>(
        "select default_id from project_storage_settings where singleton",
    )
    .fetch_one(&mut **tx)
    .await?
    .ok_or_else(|| ApiError::storage("resolve default location"))
}

/// Pin identity without blocking renames, credential rotation or default changes.
/// Removal takes the conflicting row lock with NOWAIT and reports a conflict.
pub(in crate::library) async fn reserve(
    tx: &mut PgTransaction<'_>,
    id: Uuid,
) -> Result<(), ApiError> {
    sqlx::query("select id from project_storage_locations where id=$1 for key share")
        .bind(id)
        .fetch_optional(&mut **tx)
        .await?
        .ok_or_else(conflict)?;
    Ok(())
}

/// Shut out every writer until this transaction ends, or return None if one is
/// busy. Two S3 addresses can name the same bucket, so take those together and
/// let nobody register another one meanwhile. That needs the table lock: row
/// locks only cover locations that already exist.
pub(in crate::library) async fn try_exclusive(
    tx: &mut PgTransaction<'_>,
    id: Uuid,
) -> Result<Option<Vec<Uuid>>, ApiError> {
    let table = sqlx::query("lock table project_storage_locations in share mode nowait")
        .execute(&mut **tx)
        .await;
    match table {
        Ok(_) => (),
        Err(error) if busy(&error) => return Ok(None),
        Err(error) => return Err(error.into()),
    }
    let locked = sqlx::query_scalar(
        "select id from project_storage_locations where id=$1 or (root is null and exists (
             select from project_storage_locations where id=$1 and root is null))
         order by id for update nowait",
    )
    .bind(id)
    .fetch_all(&mut **tx)
    .await;
    match locked {
        Ok(ids) => Ok(ids.contains(&id).then_some(ids)),
        Err(error) if busy(&error) => Ok(None),
        Err(error) => Err(error.into()),
    }
}

fn busy(error: &sqlx::Error) -> bool {
    error.as_database_error().and_then(|e| e.code()).as_deref() == Some("55P03")
}

pub(super) async fn remove(tx: &mut PgTransaction<'_>, id: Uuid) -> Result<(), ApiError> {
    sqlx::query("select id from project_storage_locations where id=$1 for update nowait")
        .bind(id)
        .fetch_one(&mut **tx)
        .await
        .map_err(|error| {
            if busy(&error) {
                conflict()
            } else {
                error.into()
            }
        })?;
    let result = sqlx::query(
        "delete from project_storage_locations where id=$1 and kind <> 'deployment'
         and not exists(select from project_storage_settings where default_id=$1)
         and not exists(select from project_location_references where location_id=$1)",
    )
    .bind(id)
    .execute(&mut **tx)
    .await?;
    if result.rows_affected() == 0 {
        return Err(conflict());
    }
    Ok(())
}

/// Register the deployment destination without retargeting an in-use location.
pub(crate) async fn register_deployment(
    pool: &PgPool,
    storage: &Storage,
) -> Result<(), sqlx::Error> {
    let mut tx = pool.begin().await?;
    lock(&mut tx).await?;
    let Some(bucket) = storage.deployment_bucket() else {
        return tx.commit().await;
    };
    let digest = bucket.id.as_slice();
    let inserted: Option<Uuid> = sqlx::query_scalar(
        "insert into project_storage_locations (kind,name,bound_destination)
         select 'deployment', candidate, $1
         from (select n, case when n=1 then 'Workshop Library' else 'Workshop Library ' || n end candidate
               from generate_series(1,1+(select count(*) from project_storage_locations)) n) names
         where not exists (select from project_storage_locations
                           where kind='deployment' or lower(name)=lower(candidate))
         order by n limit 1 returning id",
    )
    .bind(digest)
    .fetch_optional(&mut *tx)
    .await?;
    if inserted.is_some() || reconcile_deployment(&mut tx, digest).await? {
        sqlx::query(
            "update project_storage_settings
             set default_id=coalesce(default_id,$1), revision=gen_random_uuid() where singleton",
        )
        .bind(inserted)
        .execute(&mut *tx)
        .await?;
    }
    tx.commit().await
}

async fn reconcile_deployment(
    tx: &mut PgTransaction<'_>,
    digest: &[u8],
) -> Result<bool, sqlx::Error> {
    // A corrected deployment with no references gets a fresh ID, invalidating
    // stale import forms instead of redirecting them.
    let candidate: Option<Uuid> = sqlx::query_scalar(
        "select id from project_storage_locations
         where kind='deployment' and bound_destination is distinct from $1
         for update skip locked",
    )
    .bind(digest)
    .fetch_optional(&mut **tx)
    .await?;
    let Some(id) = candidate else {
        return Ok(false);
    };
    let changed = sqlx::query(
        "update project_storage_locations set bound_destination=$1, revision_rules='{}', id=gen_random_uuid()
         where id=$2 and not exists(select from project_location_references where location_id=$2)",
    )
    .bind(digest)
    .bind(id)
    .execute(&mut **tx)
    .await?;
    Ok(changed.rows_affected() == 1)
}
