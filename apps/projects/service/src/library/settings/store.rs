mod deployment;

use sea_query::{
    Asterisk, Expr, ExprTrait, LockBehavior, LockType, Order, PostgresQueryBuilder, Query,
    SelectStatement,
};
use sea_query_sqlx::SqlxBinder;
use sqlx::{AssertSqlSafe, PgExecutor, PgPool, PgTransaction};
use uuid::Uuid;

#[cfg(any(target_os = "linux", target_os = "macos"))]
use prism3d_storage::registry::Location as EnrolledLocation;
#[cfg(any(target_os = "linux", target_os = "macos"))]
use sea_query::{Func, extension::postgres::PgFunc};

use super::{ApiError, Destination, conflict};

pub(crate) use deployment::register_deployment;

pub(super) const LOCATIONS: &str = "project_storage_locations";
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

pub(super) async fn read(pool: &PgPool) -> Result<Registry, sqlx::Error> {
    let mut tx = pool.begin().await?;
    let settings = snapshot(&mut tx, LockType::Share).await?;
    let (sql, args) = locations()
        .order_by("created_at", Order::Asc)
        .order_by("id", Order::Asc)
        .build_sqlx(PostgresQueryBuilder);
    let locations = sqlx::query_as_with(AssertSqlSafe(sql), args)
        .fetch_all(&mut *tx)
        .await?;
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

pub(super) async fn location<'a>(db: impl PgExecutor<'a>, id: Uuid) -> Result<Location, ApiError> {
    let (sql, args) = locations()
        .and_where(Expr::col("id").eq(id))
        .build_sqlx(PostgresQueryBuilder);
    sqlx::query_as_with(AssertSqlSafe(sql), args)
        .fetch_optional(db)
        .await?
        .ok_or_else(conflict)
}

pub(in crate::library) async fn lock(tx: &mut PgTransaction<'_>) -> Result<Snapshot, sqlx::Error> {
    snapshot(tx, LockType::Update).await
}

async fn snapshot(tx: &mut PgTransaction<'_>, lock: LockType) -> Result<Snapshot, sqlx::Error> {
    let (sql, args) = Query::select()
        .columns(["revision", "default_id"])
        .from(SETTINGS)
        .and_where(Expr::col("singleton"))
        .lock(lock)
        .build_sqlx(PostgresQueryBuilder);
    sqlx::query_as_with(AssertSqlSafe(sql), args)
        .fetch_one(&mut **tx)
        .await
}

/// Replace the singleton settings under lock. Connections live in the separate
/// location rows; an edit must publish their changes and the new revision together.
pub(super) async fn replace(
    tx: &mut PgTransaction<'_>,
    snapshot: &Snapshot,
) -> Result<(), sqlx::Error> {
    let (sql, args) = Query::update()
        .table(SETTINGS)
        .value("revision", snapshot.revision)
        .value("default_id", snapshot.default_id)
        .and_where(Expr::col("singleton"))
        .build_sqlx(PostgresQueryBuilder);
    sqlx::query_with(AssertSqlSafe(sql), args)
        .execute(&mut **tx)
        .await?;
    Ok(())
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
pub(super) async fn project_destinations(
    tx: &mut PgTransaction<'_>,
    enrolled: &[EnrolledLocation],
) -> Result<bool, ApiError> {
    let ids: Vec<Uuid> = enrolled.iter().map(|location| location.id.into()).collect();
    let names: Vec<&str> = enrolled
        .iter()
        .map(|location| location.name.as_str())
        .collect();
    let revisions: Vec<Uuid> = enrolled
        .iter()
        .map(|location| location.revision.into())
        .collect();
    // The typed parallel arrays become one named relation for the null-safe,
    // changed-only projection. Keep the batch and its upsert in one statement.
    // ast-grep-ignore: owner-handwritten-query
    let changed = sqlx::query(
        "insert into project_storage_locations (id,name,kind,storage_revision)
         select enrolled.id, enrolled.name, 'managed', enrolled.revision
         from unnest($1::uuid[],$2::text[],$3::uuid[]) as enrolled(id,name,revision)
         left join project_storage_locations saved on saved.id=enrolled.id
         where saved.id is null or (saved.kind='managed' and
             (saved.name, saved.storage_revision) is distinct from (enrolled.name, enrolled.revision))
         on conflict (id) do update set name=excluded.name, storage_revision=excluded.storage_revision",
    )
    .bind(ids)
    .bind(names)
    .bind(revisions)
    .execute(&mut **tx)
    .await?;
    Ok(changed.rows_affected() != 0)
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
pub(super) async fn prune_destinations(
    tx: &mut PgTransaction<'_>,
    enrolled: &[EnrolledLocation],
    is_initial: impl Fn(Uuid) -> bool,
) -> Result<bool, ApiError> {
    let ids: Vec<Uuid> = enrolled.iter().map(|location| location.id.into()).collect();
    let (sql, args) = Query::select()
        .column("id")
        .from(LOCATIONS)
        .and_where(Expr::col("kind").eq("managed"))
        .and_where(Expr::col("id").ne(PgFunc::all(ids)))
        .lock_with_behavior(LockType::Update, LockBehavior::SkipLocked)
        .build_sqlx(PostgresQueryBuilder);
    let absent = sqlx::query_scalar_with(AssertSqlSafe(sql), args)
        .fetch_all(&mut **tx)
        .await?;
    let mut changed = false;
    for id in absent {
        if !is_initial(id) {
            changed |= delete_unused(tx, id).await?;
        }
    }
    Ok(changed)
}

// A missing row still fenced by a writer can keep its name until the next sync.
// Never commit a Storage name change that this Projects projection would reject.
#[cfg(any(target_os = "linux", target_os = "macos"))]
pub(super) async fn check_projected_name(
    tx: &mut PgTransaction<'_>,
    name: &str,
    same_id: Option<Uuid>,
) -> Result<(), ApiError> {
    let held = Query::select()
        .expr(1_i32)
        .from(LOCATIONS)
        .and_where(distinct_from("id", Expr::val(same_id)))
        .and_where(Expr::from(Func::lower(Expr::col("name"))).eq(Func::lower(name.trim())))
        .take();
    let (sql, args) = Query::select()
        .expr(Expr::exists(held))
        .build_sqlx(PostgresQueryBuilder);
    let held: bool = sqlx::query_scalar_with(AssertSqlSafe(sql), args)
        .fetch_one(&mut **tx)
        .await?;
    if held { Err(conflict()) } else { Ok(()) }
}

fn distinct_from(column: &'static str, value: Expr) -> Expr {
    Expr::cust_with_exprs("$1 IS DISTINCT FROM $2", [Expr::col(column), value])
}

pub(in crate::library) async fn default_id(tx: &mut PgTransaction<'_>) -> Result<Uuid, ApiError> {
    let (sql, args) = Query::select()
        .column("default_id")
        .from(SETTINGS)
        .and_where(Expr::col("singleton"))
        .build_sqlx(PostgresQueryBuilder);
    sqlx::query_scalar_with::<_, Option<Uuid>, _>(AssertSqlSafe(sql), args)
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
    let (sql, args) = Query::select()
        .column("id")
        .from(LOCATIONS)
        .and_where(Expr::col("id").eq(id))
        .lock(LockType::KeyShare)
        .build_sqlx(PostgresQueryBuilder);
    sqlx::query_with(AssertSqlSafe(sql), args)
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
    // ast-grep-ignore: owner-handwritten-query
    let table = sqlx::query("lock table project_storage_locations in share mode nowait")
        .execute(&mut **tx)
        .await;
    match table {
        Ok(_) => (),
        Err(error) if busy(&error) => return Ok(None),
        Err(error) => return Err(error.into()),
    }
    let remote = Query::select()
        .expr(1_i32)
        .from(LOCATIONS)
        .and_where(Expr::col("id").eq(id))
        .and_where(Expr::col("root").is_null())
        .take();
    let (sql, args) = Query::select()
        .column("id")
        .from(LOCATIONS)
        .and_where(
            Expr::col("id")
                .eq(id)
                .or(Expr::col("root").is_null().and(Expr::exists(remote))),
        )
        .order_by("id", Order::Asc)
        .lock_with_behavior(LockType::Update, LockBehavior::Nowait)
        .build_sqlx(PostgresQueryBuilder);
    let locked = sqlx::query_scalar_with(AssertSqlSafe(sql), args)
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
    let (sql, args) = Query::select()
        .column("id")
        .from(LOCATIONS)
        .and_where(Expr::col("id").eq(id))
        .lock_with_behavior(LockType::Update, LockBehavior::Nowait)
        .build_sqlx(PostgresQueryBuilder);
    sqlx::query_with(AssertSqlSafe(sql), args)
        .fetch_optional(&mut **tx)
        .await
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
async fn delete_unused(tx: &mut PgTransaction<'_>, id: Uuid) -> Result<bool, ApiError> {
    let default = Query::select()
        .expr(1_i32)
        .from(SETTINGS)
        .and_where(Expr::col("default_id").eq(id))
        .take();
    let (sql, args) = Query::delete()
        .from_table(LOCATIONS)
        .and_where(Expr::col("id").eq(id))
        .and_where(Expr::col("kind").ne("deployment"))
        .and_where(Expr::exists(default).not())
        .and_where(unreferenced(id))
        .build_sqlx(PostgresQueryBuilder);
    let result = sqlx::query_with(AssertSqlSafe(sql), args)
        .execute(&mut **tx)
        .await?;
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
