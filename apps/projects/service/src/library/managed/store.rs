use std::collections::{BTreeMap, BTreeSet};

use prism3d_contracts::storage::objects_v1::{
    Content, LocationId, ObjectId, ObjectRef, ReleaseRequest, VERSION, WriteRequest,
};
use sea_query::{
    Expr, ExprTrait, LockType, NullOrdering, OnConflict, Order, Query, Returning, SelectStatement,
};
use uuid::Uuid;

use super::{BindError, Error, ManagedStorage};
use crate::database::{
    Pool, Read, Transaction, expressions::uuid, query_pool, query_read, query_tx,
};
use crate::three_mf::BlobKey;

const MANAGED_STORAGE: &str = "project_managed_storage";
const OBJECTS: &str = "project_managed_objects";
const RELEASES: &str = "project_managed_releases";
const SETTINGS: &str = "project_storage_settings";
const LOCATIONS: &str = "project_storage_locations";

// Even a release journal INSERT binds at most three values per digest.
pub(in crate::library) const DIGEST_BATCH: usize = 256;

pub(in crate::library) fn binding() -> SelectStatement {
    Query::select()
        .columns(["lineage", "contract_version"])
        .from(MANAGED_STORAGE)
        .take()
}

pub(super) async fn bind(pool: &Pool, storage: Option<&ManagedStorage>) -> Result<(), BindError> {
    let lineage = storage.map(|storage| storage.lineage);
    let mut tx = pool.begin().await?;
    lock_settings(&mut tx).await?;
    if let Some(lineage) = lineage {
        bind_lineage(&mut tx, lineage).await?;
    }
    let saved: Option<(Uuid, i32)> = query_tx!(&mut tx, binding(), query_as_with, fetch_optional)?;
    if saved != lineage.map(|id| (id, i32::from(VERSION))) {
        return Err(BindError::History);
    }
    if let Some((id, name)) = storage.and_then(|storage| storage.initial.as_ref()) {
        select_initial(&mut tx, (*id).into(), name).await?;
    }
    tx.commit().await?;
    Ok(())
}

async fn bind_lineage(tx: &mut Transaction<'_>, lineage: Uuid) -> Result<(), BindError> {
    let has_binding = Query::select()
        .expr(Expr::val(1_i32))
        .from(MANAGED_STORAGE)
        .take();
    let has_locations = Query::select()
        .expr(Expr::val(1_i32))
        .from(LOCATIONS)
        .take();
    let query = Query::select()
        .expr(
            Expr::exists(has_binding)
                .not()
                .and(Expr::exists(has_locations)),
        )
        .take();
    let legacy: bool = query_tx!(tx, query, query_scalar_with, fetch_one)?;
    if legacy {
        return Err(BindError::LegacyLibrary);
    }
    let query = Query::insert()
        .into_table(MANAGED_STORAGE)
        .columns(["lineage", "contract_version"])
        .values([Expr::val(lineage), Expr::val(i32::from(VERSION))])
        .expect("the lineage and contract version are both specified")
        .on_conflict(OnConflict::column("singleton").do_nothing().to_owned())
        .take();
    query_tx!(tx, query, query_with, execute)?;
    Ok(())
}

fn unconfigured_default() -> Expr {
    Expr::col("singleton").and(Expr::col("default_id").is_null())
}

async fn select_initial(
    tx: &mut Transaction<'_>,
    initial: Uuid,
    name: &str,
) -> Result<(), sqlx::Error> {
    let missing_default = Query::select()
        .expr(Expr::val(1_i32))
        .from(SETTINGS)
        .and_where(unconfigured_default())
        .take();
    let proposed = Query::select()
        .exprs([Expr::val(initial), Expr::val(name), Expr::val("managed")])
        .and_where(Expr::exists(missing_default))
        .take();
    let query = Query::insert()
        .into_table(LOCATIONS)
        .columns(["id", "name", "kind"])
        .select_from(proposed)
        .expect("the proposed default supplies all three location fields")
        .on_conflict(OnConflict::column("id").do_nothing().to_owned())
        .take();
    query_tx!(tx, query, query_with, execute)?;
    let query = Query::update()
        .table(SETTINGS)
        .value("default_id", initial)
        .value("revision", uuid(tx.engine()))
        .and_where(unconfigured_default())
        .take();
    query_tx!(tx, query, query_with, execute)?;
    Ok(())
}

async fn lock_settings(tx: &mut Transaction<'_>) -> Result<(), sqlx::Error> {
    let query = Query::select()
        .column("singleton")
        .from(SETTINGS)
        .and_where(Expr::col("singleton"))
        .lock(LockType::Update)
        .take();
    query_tx!(tx, query, query_with, execute)?;
    Ok(())
}

pub(super) struct Intent {
    pub request: WriteRequest,
    pub object: Option<ObjectId>,
}

pub(super) async fn claim(
    pool: &Pool,
    location: LocationId,
    content: Content,
) -> Result<Intent, Error> {
    let size = i64::try_from(content.bytes)?;
    let query = Query::insert()
        .into_table(OBJECTS)
        .columns(["location_id", "digest", "size"])
        .values_panic([
            Expr::val(Uuid::from(location)),
            Expr::val(content.sha256.to_vec()),
            Expr::val(size),
        ])
        .on_conflict(
            OnConflict::columns(["location_id", "digest"])
                .update_column("size")
                .action_and_where(Expr::col((OBJECTS, "size")).equals(("excluded", "size")))
                .to_owned(),
        )
        .returning(Returning::new().columns(["write_id", "object_id"]))
        .take();
    let (write, object): (Uuid, Option<Uuid>) =
        query_pool!(pool, query, query_as_with, fetch_optional)?.ok_or(Error::Evidence)?;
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
    pool: &Pool,
    request: WriteRequest,
    object: ObjectId,
) -> Result<(), Error> {
    let object = Uuid::from(object);
    let query = Query::update()
        .table(OBJECTS)
        .value("object_id", object)
        .and_where(Expr::col("write_id").eq(Uuid::from(request.id)))
        .and_where(
            Expr::col("object_id")
                .is_null()
                .or(Expr::col("object_id").eq(object)),
        )
        .take();
    let rows = query_pool!(pool, query, query_with, execute)?.rows_affected();
    if rows != 1 {
        return Err(Error::Evidence);
    }
    Ok(())
}

pub(super) async fn reference<'a, 't: 'a>(
    db: impl Into<Read<'a, 't>>,
    location: LocationId,
    sha256: [u8; 32],
) -> Result<ObjectRef, Error> {
    let db = db.into();
    let query = Query::select()
        .columns(["size", "object_id"])
        .from(OBJECTS)
        .and_where(Expr::col("location_id").eq(Uuid::from(location)))
        .and_where(Expr::col("digest").eq(sha256.to_vec()))
        .and_where(Expr::col("object_id").is_not_null())
        .take();
    let (size, object): (i64, Uuid) =
        query_read!(db, query, query_as_with, fetch_optional)?.ok_or(Error::Evidence)?;
    let bytes = u64::try_from(size)?;
    Ok(ObjectRef {
        object: object.into(),
        content: Content { bytes, sha256 },
    })
}

pub(super) async fn queue_release(
    tx: &mut Transaction<'_>,
    location: Uuid,
    keys: impl IntoIterator<Item = BlobKey>,
) -> Result<(), Error> {
    let keys: Vec<_> = keys.into_iter().collect();
    for batch in keys.chunks(DIGEST_BATCH) {
        let unlink = Query::delete()
            .from_table(OBJECTS)
            .and_where(Expr::col("location_id").eq(location))
            .and_where(requested_digests(batch))
            .and_where(Expr::col("object_id").is_not_null())
            .returning(Returning::new().columns(["object_id", "digest", "size"]))
            .take();
        let unlinked: Vec<(Uuid, Vec<u8>, i64)> = query_tx!(tx, unlink, query_as_with, fetch_all)?;
        if unlinked.is_empty() {
            continue;
        }
        // Journal exactly the rows that were unlinked, under the same location
        // protection and in the same transaction as the deletion.
        let mut journal = Query::insert();
        journal
            .into_table(RELEASES)
            .columns(["object_id", "digest", "size"]);
        for (object, digest, size) in unlinked {
            journal.values_panic([Expr::val(object), Expr::val(digest), Expr::val(size)]);
        }
        query_tx!(tx, journal, query_with, execute)?;
    }
    Ok(())
}

fn requested_digests(keys: &[BlobKey]) -> Expr {
    Expr::col("digest").is_in(keys.iter().map(|key| key.bytes().to_vec()))
}

pub(in crate::library) async fn pending_inputs(
    tx: &mut Transaction<'_>,
    location: Uuid,
    unused: &BTreeSet<BlobKey>,
) -> sqlx::Result<BTreeSet<BlobKey>> {
    let mut protected = BTreeSet::new();
    let keys: Vec<_> = unused.iter().copied().collect();
    for batch in keys.chunks(DIGEST_BATCH) {
        let operations = Query::select()
            .column("operation_id")
            .from("project_tier_moves")
            .and_where(Expr::col("destination_id").eq(location))
            .take();
        let query = Query::select()
            .distinct()
            .column("digest")
            .from("project_tier_inputs")
            .and_where(Expr::col("operation_id").in_subquery(operations))
            .and_where(requested_digests(batch))
            .take();
        let rows: Vec<Vec<u8>> = query_tx!(tx, query, query_scalar_with, fetch_all)?;
        let held: BTreeSet<_> = rows.into_iter().collect();
        protected.extend(
            batch
                .iter()
                .filter(|key| held.contains(key.bytes().as_slice())),
        );
    }
    Ok(protected)
}

pub(in crate::library) fn published(location: LocationId, keys: &[BlobKey]) -> SelectStatement {
    Query::select()
        .columns(["digest", "size", "object_id"])
        .from(OBJECTS)
        .and_where(Expr::col("location_id").eq(Uuid::from(location)))
        .and_where(requested_digests(keys))
        .and_where(Expr::col("object_id").is_not_null())
        .take()
}

pub(in crate::library) fn publication(
    (digest, size, object): (Vec<u8>, i64, Uuid),
) -> Result<ObjectRef, Error> {
    Ok(ObjectRef {
        object: object.into(),
        content: stored_content(digest, size)?,
    })
}

pub(super) async fn parts(
    pool: &Pool,
    location: LocationId,
    keys: &[BlobKey],
) -> Result<BTreeMap<[u8; 32], ObjectRef>, Error> {
    if keys.is_empty() {
        return Ok(BTreeMap::new());
    }
    let mut tx = pool.read().await?;
    let mut parts = BTreeMap::new();
    for batch in keys.chunks(DIGEST_BATCH) {
        let query = published(location, batch);
        let rows = query_tx!(&mut tx, query, query_as_with, fetch_all)?;
        for row in rows {
            let reference = publication(row)?;
            parts.insert(reference.content.sha256, reference);
        }
    }
    tx.commit().await?;
    Ok(parts)
}

pub(super) async fn releases(pool: &Pool) -> Result<Vec<ReleaseRequest>, Error> {
    let query = Query::select()
        .columns(["id", "object_id", "digest", "size"])
        .from(RELEASES)
        .order_by_with_nulls("last_attempt_at", Order::Asc, NullOrdering::First)
        .order_by("id", Order::Asc)
        .limit(128)
        .take();
    let entries: Vec<(Uuid, Uuid, Vec<u8>, i64)> =
        query_pool!(pool, query, query_as_with, fetch_all)?;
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
    pool: &Pool,
    confirmed: &[Uuid],
    failed: &[Uuid],
) -> Result<(), Error> {
    let mut tx = pool.begin().await?;
    let delete = Query::delete()
        .from_table(RELEASES)
        .and_where(Expr::col("id").is_in(confirmed.iter().copied()))
        .take();
    query_tx!(&mut tx, delete, query_with, execute)?;
    let defer = Query::update()
        .table(RELEASES)
        .value("last_attempt_at", tx.now())
        .and_where(Expr::col("id").is_in(failed.iter().copied()))
        .take();
    query_tx!(&mut tx, defer, query_with, execute)?;
    tx.commit().await?;
    Ok(())
}
