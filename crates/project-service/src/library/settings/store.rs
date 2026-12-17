use sqlx::{PgExecutor, PgTransaction};
use uuid::Uuid;

use super::{Destination, DestinationId};

pub(super) struct External {
    pub destination: Destination,
    pub credentials: Vec<u8>,
}

pub(in crate::library) struct Snapshot {
    pub(super) revision: Uuid,
    pub(super) external: Option<External>,
    pub(super) bound_destination: Option<Vec<u8>>,
    pub(super) destination_locked: bool,
}

#[derive(sqlx::FromRow)]
struct Row {
    revision: Uuid,
    endpoint: Option<String>,
    bucket: Option<String>,
    region: Option<String>,
    credentials: Option<Vec<u8>>,
    bound_destination: Option<Vec<u8>>,
    destination_locked: bool,
}

pub(in crate::library) async fn read<'a>(db: impl PgExecutor<'a>) -> Result<Snapshot, sqlx::Error> {
    let row: Row = sqlx::query_as(
        "select revision, endpoint, bucket, region, credentials, bound_destination,
                bound_destination is not null or exists(select 1 from project_file_revisions)
                    as destination_locked
         from project_storage_settings where singleton",
    )
    .fetch_one(db)
    .await?;
    Ok(Snapshot {
        revision: row.revision,
        external: row.bucket.zip(row.region).zip(row.credentials).map(
            |((bucket, region), credentials)| External {
                destination: Destination {
                    endpoint: row.endpoint,
                    bucket,
                    region,
                },
                credentials,
            },
        ),
        bound_destination: row.bound_destination,
        destination_locked: row.destination_locked,
    })
}

pub(in crate::library) async fn lock(tx: &mut PgTransaction<'_>) -> Result<Snapshot, sqlx::Error> {
    sqlx::query("select singleton from project_storage_settings where singleton for update")
        .execute(&mut **tx)
        .await?;
    // Start a fresh statement after acquiring the lock to see imports that
    // committed while it waited.
    read(&mut **tx).await
}

pub(super) async fn replace(
    tx: &mut PgTransaction<'_>,
    snapshot: &Snapshot,
) -> Result<(), sqlx::Error> {
    let external = snapshot.external.as_ref();
    sqlx::query(
        "update project_storage_settings
         set revision = $1, endpoint = $2, bucket = $3, region = $4, credentials = $5
         where singleton",
    )
    .bind(snapshot.revision)
    .bind(external.and_then(|x| x.destination.endpoint.as_deref()))
    .bind(external.map(|x| x.destination.bucket.as_str()))
    .bind(external.map(|x| x.destination.region.as_str()))
    .bind(external.map(|x| x.credentials.as_slice()))
    .execute(&mut **tx)
    .await?;
    Ok(())
}

pub(in crate::library) async fn bind(
    tx: &mut PgTransaction<'_>,
    destination: DestinationId,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "update project_storage_settings set bound_destination = $1
         where singleton and bound_destination is null",
    )
    .bind(destination.as_slice())
    .execute(&mut **tx)
    .await?;
    Ok(())
}
