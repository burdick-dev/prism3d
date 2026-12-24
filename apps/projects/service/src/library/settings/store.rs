mod deployment;
mod legacy;
#[cfg(any(target_os = "linux", target_os = "macos"))]
mod projection;

use sea_query::{
    Asterisk, BinOper, Expr, ExprTrait, LockBehavior, LockType, Order, Query, SelectStatement,
};
use uuid::Uuid;

use super::{ApiError, Destination, conflict};
use crate::database::{Engine, Pool, Read, Transaction, query_pool, query_read, query_tx};

pub(crate) use deployment::register_deployment;
pub(super) use legacy::{insert_filesystem, insert_s3, rename, rotate};
#[cfg(any(target_os = "linux", target_os = "macos"))]
pub(super) use projection::{check_projected_name, project_destinations, prune_destinations};

const LOCATIONS: &str = "project_storage_locations";
const SETTINGS: &str = "project_storage_settings";
const REFERENCES: &str = "project_location_references";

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

pub(super) async fn read(pool: &Pool) -> Result<Registry, sqlx::Error> {
    // PostgreSQL takes the settings share lock before reading any locations.
    // SQLite can read both from a single snapshot without reserving its writer.
    let mut tx = match pool.engine() {
        Engine::Postgres => pool.begin().await?,
        Engine::Sqlite => pool.read().await?,
    };
    let settings = snapshot(&mut tx, LockType::Share).await?;
    let locations = query_tx!(
        &mut tx,
        locations()
            .order_by("created_at", Order::Asc)
            .order_by("id", Order::Asc),
        query_as_with,
        fetch_all
    )?;
    tx.commit().await?;
    Ok(Registry {
        settings,
        locations,
    })
}

fn locations() -> SelectStatement {
    let references = Query::select()
        .expr(1_i32)
        .from(REFERENCES)
        .and_where(Expr::col("location_id").equals((LOCATIONS, "id")))
        .take();
    Query::select()
        .column((LOCATIONS, Asterisk))
        .expr_as(Expr::exists(references), "in_use")
        .from(LOCATIONS)
        .take()
}

pub(super) async fn location<'a, 't: 'a>(
    db: impl Into<Read<'a, 't>>,
    id: Uuid,
) -> Result<Location, ApiError> {
    query_read!(
        db.into(),
        locations().and_where(Expr::col("id").eq(id)),
        query_as_with,
        fetch_optional
    )?
    .ok_or_else(conflict)
}

pub(super) async fn configured(pool: &Pool) -> Result<bool, sqlx::Error> {
    let locations = Query::select().expr(1_i32).from(LOCATIONS).take();
    query_pool!(
        pool,
        Query::select().expr(Expr::exists(locations)),
        query_scalar_with,
        fetch_one
    )
}

pub(in crate::library) async fn lock(tx: &mut Transaction<'_>) -> Result<Snapshot, sqlx::Error> {
    snapshot(tx, LockType::Update).await
}

pub(super) async fn begin_edit(
    pool: &Pool,
    removing: bool,
) -> Result<Transaction<'static>, ApiError> {
    // Refuse an explicit removal rather than waiting for a writer. PostgreSQL
    // checks the target row below; SQLite's reservation is owner-wide.
    if removing && pool.engine() == Engine::Sqlite {
        return pool.try_begin().await?.ok_or_else(conflict);
    }
    Ok(pool.begin().await?)
}

async fn snapshot(tx: &mut Transaction<'_>, lock: LockType) -> Result<Snapshot, sqlx::Error> {
    query_tx!(
        tx,
        Query::select()
            .columns(["revision", "default_id"])
            .from(SETTINGS)
            .and_where(Expr::col("singleton"))
            .lock(lock),
        query_as_with,
        fetch_one
    )
}

/// Replace the singleton settings under lock. Connections live in the separate
/// location rows; an edit must publish their changes and the new revision together.
pub(super) async fn replace(
    tx: &mut Transaction<'_>,
    snapshot: &Snapshot,
) -> Result<(), sqlx::Error> {
    query_tx!(
        tx,
        Query::update()
            .table(SETTINGS)
            .value("revision", snapshot.revision)
            .value("default_id", snapshot.default_id)
            .and_where(Expr::col("singleton")),
        query_with,
        execute
    )?;
    Ok(())
}

fn distinct_from(column: Expr, value: Expr) -> Expr {
    column.binary(BinOper::Custom("IS DISTINCT FROM"), value)
}

pub(in crate::library) async fn default_id(tx: &mut Transaction<'_>) -> Result<Uuid, ApiError> {
    let id: Option<Uuid> = query_tx!(
        tx,
        Query::select()
            .column("default_id")
            .from(SETTINGS)
            .and_where(Expr::col("singleton")),
        query_scalar_with,
        fetch_one
    )?;
    id.ok_or_else(|| ApiError::storage("resolve default location"))
}

/// Pin the location identity until publication. PostgreSQL's key-share lock
/// still allows renames, credential rotation and default changes; SQLite
/// carries the pin even when byte I/O releases its writer reservation.
pub(in crate::library) async fn reserve(
    tx: &mut Transaction<'_>,
    id: Uuid,
) -> Result<(), ApiError> {
    query_tx!(
        tx,
        Query::select()
            .column("id")
            .from(LOCATIONS)
            .and_where(Expr::col("id").eq(id))
            .lock(LockType::KeyShare),
        query_with,
        fetch_optional
    )?
    .ok_or_else(conflict)?;
    tx.pin_location(id);
    Ok(())
}

/// Return locations fenced against concurrent writes, or None if unavailable.
/// Two S3 addresses can name the same bucket, so take those together and let
/// nobody register another meanwhile. On PostgreSQL this requires a non-waiting
/// table lock as well as row locks. On SQLite the writer reservation covers both.
pub(in crate::library) async fn try_exclusive(
    tx: &mut Transaction<'_>,
    id: Uuid,
) -> Result<Option<Vec<Uuid>>, ApiError> {
    if let Transaction::Postgres(tx) = tx {
        // ast-grep-ignore: owner-handwritten-query
        let table = sqlx::query("lock table project_storage_locations in share mode nowait")
            .execute(&mut **tx)
            .await;
        match table {
            Ok(_) => (),
            Err(error) if busy(&error) => return Ok(None),
            Err(error) => return Err(error.into()),
        }
    }
    let remote = Query::select()
        .expr(1_i32)
        .from(LOCATIONS)
        .and_where(Expr::col("id").eq(id))
        .and_where(Expr::col("root").is_null())
        .take();
    let locked: Result<Vec<Uuid>, _> = query_tx!(
        tx,
        Query::select()
            .column("id")
            .from(LOCATIONS)
            .and_where(
                Expr::col("id")
                    .eq(id)
                    .or(Expr::col("root").is_null().and(Expr::exists(remote))),
            )
            .order_by("id", Order::Asc)
            .lock_with_behavior(LockType::Update, LockBehavior::Nowait),
        query_scalar_with,
        fetch_all
    );
    match locked {
        Ok(ids) if ids.contains(&id) && !ids.iter().any(|id| tx.location_pinned(*id)) => {
            Ok(Some(ids))
        }
        Ok(_) => Ok(None),
        Err(error) if busy(&error) => Ok(None),
        Err(error) => Err(error.into()),
    }
}

fn busy(error: &sqlx::Error) -> bool {
    error.as_database_error().and_then(|e| e.code()).as_deref() == Some("55P03")
}

pub(super) async fn remove(tx: &mut Transaction<'_>, id: Uuid) -> Result<(), ApiError> {
    if tx.location_pinned(id) {
        return Err(conflict());
    }
    query_tx!(
        tx,
        Query::select()
            .column("id")
            .from(LOCATIONS)
            .and_where(Expr::col("id").eq(id))
            .lock_with_behavior(LockType::Update, LockBehavior::Nowait),
        query_with,
        fetch_optional
    )
    .map_err(|error| {
        if busy(&error) {
            conflict()
        } else {
            error.into()
        }
    })?
    .ok_or_else(conflict)?;
    if !delete_unused(tx, id).await? {
        return Err(conflict());
    }
    Ok(())
}

// Recheck references after the conflicting row lock has been acquired.
async fn delete_unused(tx: &mut Transaction<'_>, id: Uuid) -> Result<bool, ApiError> {
    let default = Query::select()
        .expr(1_i32)
        .from(SETTINGS)
        .and_where(Expr::col("default_id").eq(id))
        .take();
    let result = query_tx!(
        tx,
        Query::delete()
            .from_table(LOCATIONS)
            .and_where(Expr::col("id").eq(id))
            .and_where(Expr::col("kind").ne("deployment"))
            .and_where(Expr::exists(default).not())
            .and_where(unreferenced(id)),
        query_with,
        execute
    )?;
    Ok(result.rows_affected() != 0)
}

fn unreferenced(id: Uuid) -> Expr {
    Expr::exists(
        Query::select()
            .expr(1_i32)
            .from(REFERENCES)
            .and_where(Expr::col("location_id").eq(id))
            .take(),
    )
    .not()
}
