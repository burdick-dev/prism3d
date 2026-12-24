use std::collections::BTreeMap;

use prism3d_contracts::storage::objects_v1::{
    Content, LocationId, ObjectId, ObjectRef, ReleaseRequest, VERSION, WriteRequest,
};
use sea_query::extension::postgres::PgFunc;
use sea_query::{
    Expr, ExprTrait, Func, LockType, NullOrdering, OnConflict, Order, PostgresQueryBuilder, Query,
    Returning,
};
use sea_query_sqlx::SqlxBinder;
use sqlx::{AssertSqlSafe, PgExecutor, PgPool, PgTransaction};
use uuid::Uuid;

use super::{BindError, Error, ManagedStorage};
use crate::three_mf::BlobKey;

const MANAGED_STORAGE: &str = "project_managed_storage";
const OBJECTS: &str = "project_managed_objects";
const RELEASES: &str = "project_managed_releases";
const SETTINGS: &str = "project_storage_settings";
const LOCATIONS: &str = "project_storage_locations";

pub(super) async fn bind(pool: &PgPool, storage: Option<&ManagedStorage>) -> Result<(), BindError> {
    let lineage = storage.map(|storage| storage.lineage);
    let mut tx = pool.begin().await?;
    lock_settings(&mut tx).await?;
    if let Some(lineage) = lineage {
        bind_lineage(&mut tx, lineage).await?;
    }
    let (sql, args) = Query::select()
        .columns(["lineage", "contract_version"])
        .from(MANAGED_STORAGE)
        .build_sqlx(PostgresQueryBuilder);
    let saved: Option<(Uuid, i32)> = sqlx::query_as_with(AssertSqlSafe(sql), args)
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

async fn bind_lineage(tx: &mut PgTransaction<'_>, lineage: Uuid) -> Result<(), BindError> {
    let has_binding = Query::select()
        .expr(Expr::val(1_i32))
        .from(MANAGED_STORAGE)
        .take();
    let has_locations = Query::select()
        .expr(Expr::val(1_i32))
        .from(LOCATIONS)
        .take();
    let (sql, args) = Query::select()
        .expr(
            Expr::exists(has_binding)
                .not()
                .and(Expr::exists(has_locations)),
        )
        .build_sqlx(PostgresQueryBuilder);
    let legacy: bool = sqlx::query_scalar_with(AssertSqlSafe(sql), args)
        .fetch_one(&mut **tx)
        .await?;
    if legacy {
        return Err(BindError::LegacyLibrary);
    }
    let (sql, args) = Query::insert()
        .into_table(MANAGED_STORAGE)
        .columns(["lineage", "contract_version"])
        .values([Expr::val(lineage), Expr::val(i32::from(VERSION))])
        .expect("the lineage and contract version are both specified")
        .on_conflict(OnConflict::column("singleton").do_nothing().to_owned())
        .build_sqlx(PostgresQueryBuilder);
    sqlx::query_with(AssertSqlSafe(sql), args)
        .execute(&mut **tx)
        .await?;
    Ok(())
}

fn unconfigured_default() -> Expr {
    Expr::col("singleton").and(Expr::col("default_id").is_null())
}

async fn select_initial(
    tx: &mut PgTransaction<'_>,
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
    let (sql, args) = Query::insert()
        .into_table(LOCATIONS)
        .columns(["id", "name", "kind"])
        .select_from(proposed)
        .expect("the proposed default supplies all three location fields")
        .on_conflict(OnConflict::column("id").do_nothing().to_owned())
        .build_sqlx(PostgresQueryBuilder);
    sqlx::query_with(AssertSqlSafe(sql), args)
        .execute(&mut **tx)
        .await?;
    let (sql, args) = Query::update()
        .table(SETTINGS)
        .value("default_id", initial)
        .value("revision", Func::cust("gen_random_uuid"))
        .and_where(unconfigured_default())
        .build_sqlx(PostgresQueryBuilder);
    sqlx::query_with(AssertSqlSafe(sql), args)
        .execute(&mut **tx)
        .await?;
    Ok(())
}

async fn lock_settings(tx: &mut PgTransaction<'_>) -> Result<(), sqlx::Error> {
    let (sql, args) = Query::select()
        .column("singleton")
        .from(SETTINGS)
        .and_where(Expr::col("singleton"))
        .lock(LockType::Update)
        .build_sqlx(PostgresQueryBuilder);
    sqlx::query_with(AssertSqlSafe(sql), args)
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
    let (sql, args) = Query::insert()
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
        .build_sqlx(PostgresQueryBuilder);
    let (write, object): (Uuid, Option<Uuid>) = sqlx::query_as_with(AssertSqlSafe(sql), args)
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
    let object = Uuid::from(object);
    let (sql, args) = Query::update()
        .table(OBJECTS)
        .value("object_id", object)
        .and_where(Expr::col("write_id").eq(Uuid::from(request.id)))
        .and_where(
            Expr::col("object_id")
                .is_null()
                .or(Expr::col("object_id").eq(object)),
        )
        .build_sqlx(PostgresQueryBuilder);
    let rows = sqlx::query_with(AssertSqlSafe(sql), args)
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
    let (sql, args) = Query::select()
        .columns(["size", "object_id"])
        .from(OBJECTS)
        .and_where(Expr::col("location_id").eq(Uuid::from(location)))
        .and_where(Expr::col("digest").eq(sha256.to_vec()))
        .and_where(Expr::col("object_id").is_not_null())
        .build_sqlx(PostgresQueryBuilder);
    let (size, object): (i64, Uuid) = sqlx::query_as_with(AssertSqlSafe(sql), args)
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
    // Only the rows actually unlinked by this statement may be journaled.
    // ast-grep-ignore: owner-handwritten-query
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
    let (sql, args) = Query::select()
        .columns(["digest", "size", "object_id"])
        .from(OBJECTS)
        .and_where(Expr::col("location_id").eq(Uuid::from(location)))
        .and_where(Expr::col("digest").eq(PgFunc::any(digests)))
        .and_where(Expr::col("object_id").is_not_null())
        .build_sqlx(PostgresQueryBuilder);
    let rows: Vec<(Vec<u8>, i64, Uuid)> = sqlx::query_as_with(AssertSqlSafe(sql), args)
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
    let (sql, args) = Query::select()
        .columns(["id", "object_id", "digest", "size"])
        .from(RELEASES)
        .order_by_with_nulls("last_attempt_at", Order::Asc, NullOrdering::First)
        .order_by("id", Order::Asc)
        .limit(128)
        .build_sqlx(PostgresQueryBuilder);
    let entries: Vec<(Uuid, Uuid, Vec<u8>, i64)> = sqlx::query_as_with(AssertSqlSafe(sql), args)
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
    // Delete confirmed releases and defer failed releases in one atomic statement.
    // ast-grep-ignore: owner-handwritten-query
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
