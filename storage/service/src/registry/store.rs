use std::path::PathBuf;

use prism3d_contracts::storage::objects_v1::LocationId;
use sea_query::{Expr, ExprTrait, PostgresQueryBuilder, Query, SqliteQueryBuilder};
use sea_query_sqlx::SqlxBinder;
use sqlx::{PgPool, SqlitePool};
use uuid::Uuid;

use super::{Installation, Location, LocationRevision, RegistryError, root};
use crate::RootMarkerId;

pub(super) enum Store {
    Sqlite(SqlitePool),
    Postgres(PgPool),
}

#[derive(sqlx::FromRow)]
pub(super) struct Binding {
    pub id: Uuid,
    pub name: String,
    pub revision: Uuid,
    pub root_key: String,
    pub marker: Uuid,
    pub bucket_binding: Option<Vec<u8>>,
    pub bucket_credentials: Option<Vec<u8>>,
    pub bucket_ready: bool,
    #[sqlx(flatten)]
    pub limits: capacity::Limits,
}

impl Binding {
    pub(super) fn local(id: LocationId, name: &str, root_key: &str, marker: RootMarkerId) -> Self {
        Self {
            id: id.into(),
            name: name.into(),
            revision: Uuid::new_v4(),
            root_key: root_key.into(),
            marker: marker.0,
            bucket_binding: None,
            bucket_credentials: None,
            bucket_ready: false,
            limits: Default::default(),
        }
    }

    pub(super) fn location(self) -> Location {
        Location {
            id: self.id.into(),
            name: self.name,
            revision: LocationRevision(self.revision),
        }
    }
}

const LOCATIONS: &str = "storage_locations";
const LOCAL_ENROLLMENTS: &str = "storage_local_enrollments";
const BINDING_COLUMNS: [&str; 5] = ["id", "name", "revision", "root_key", "marker"];
const DETAIL_COLUMNS: [&str; 6] = [
    "bucket_binding",
    "bucket_credentials",
    "bucket_ready",
    "quota_bytes",
    "warning_bytes",
    "warning_percent",
];

// SQLx keeps native UUID/row codecs and transactions on both engines. Dispatch
// only the builder and executor; the statement and its execution stay shared.
macro_rules! with_pool {
    ($store:expr, $query:expr, |$pool:ident, $sql:ident, $args:ident| $body:block) => {
        with_pool!($store, $query, |$pool, $sql, $args, _builder| $body)
    };
    ($store:expr, $query:expr, |$pool:ident, $sql:ident, $args:ident, $builder:ident| $body:block) => {
        match $store {
            Store::Sqlite($pool) => {
                let $builder = || SqliteQueryBuilder;
                let ($sql, $args) = $query.build_sqlx($builder());
                // The statements use only static identifiers and bound values.
                let $sql = sqlx::AssertSqlSafe($sql);
                $body
            }
            Store::Postgres($pool) => {
                let $builder = || PostgresQueryBuilder;
                let ($sql, $args) = $query.build_sqlx($builder());
                let $sql = sqlx::AssertSqlSafe($sql);
                $body
            }
        }
    };
}

mod buckets;
mod capacity;
mod policies;
pub(super) mod snapshots;
mod suggestion;
mod writes;
pub(super) use capacity::{Limits, Usage};
pub(super) use writes::{Decision, Disposition, Reclaim, Reservation, State, Transfer, Write};

/// Only the metadata needed for the destination list, never credentials.
#[derive(sqlx::FromRow)]
pub(super) struct CatalogEntry {
    pub id: Uuid,
    pub name: String,
    pub revision: Uuid,
    pub root_key: String,
    pub bucket: bool,
    pub initial: bool,
    pub retained: bool,
}

impl Store {
    pub(super) async fn catalog(&self) -> Result<Vec<CatalogEntry>, RegistryError> {
        let initial = Query::select()
            .expr(1)
            .from("storage_installation")
            .and_where(Expr::col("initial_location").equals((LOCATIONS, "id")))
            .take();
        let writes = Query::select()
            .expr(1)
            .from("storage_writes")
            .and_where(Expr::col("location_id").equals((LOCATIONS, "id")))
            .take();
        let query = Query::select()
            .columns(["id", "name", "revision", "root_key"])
            .expr_as(Expr::col("bucket_binding").is_not_null(), "bucket")
            .expr_as(Expr::exists(initial), "initial")
            .expr_as(Expr::exists(writes), "retained")
            .from(LOCATIONS)
            .and_where(
                Expr::col("bucket_binding")
                    .is_null()
                    .or(Expr::col("bucket_ready").eq(true)),
            )
            .order_by("name", sea_query::Order::Asc)
            .take();
        with_pool!(self, query, |pool, sql, args| {
            Ok(sqlx::query_as_with(sql, args).fetch_all(pool).await?)
        })
    }

    // Reclamation must never bootstrap a missing history.
    pub(super) async fn lineage(&self) -> Result<Uuid, sqlx::Error> {
        let query = Query::select()
            .column("lineage")
            .from("storage_installation")
            .and_where(Expr::col("singleton").eq(1_i32))
            .take();
        with_pool!(self, query, |pool, sql, args| {
            sqlx::query_scalar_with(sql, args).fetch_one(pool).await
        })
    }

    pub(super) async fn installation(&self) -> Result<Installation, RegistryError> {
        const INSTALLATION: &str = "storage_installation";
        let insert = Query::insert()
            .into_table(INSTALLATION)
            .columns(["singleton", "lineage", "initial_location"])
            .values_panic([1.into(), Uuid::new_v4().into(), Uuid::new_v4().into()])
            .on_conflict(
                sea_query::OnConflict::column("singleton")
                    .do_nothing()
                    .to_owned(),
            )
            .take();
        let saved = Query::select()
            .columns(["lineage", "initial_location"])
            .from(INSTALLATION)
            .and_where(Expr::col("singleton").eq(1_i32))
            .take();
        with_pool!(self, insert, |pool, sql, args, builder| {
            sqlx::query_with(sql, args).execute(pool).await?;
            let (sql, args) = saved.build_sqlx(builder());
            let (lineage, location): (Uuid, Uuid) =
                sqlx::query_as_with(sqlx::AssertSqlSafe(sql), args)
                    .fetch_one(pool)
                    .await?;
            Ok(Installation {
                lineage,
                initial: location.into(),
            })
        })
    }

    pub(super) async fn register(
        &self,
        binding: &Binding,
        path: PathBuf,
    ) -> Result<(), RegistryError> {
        let mut insert = Query::insert();
        binding_insert(&mut insert, binding);
        with_pool!(self, insert, |pool, sql, args, builder| {
            let mut tx = pool.begin().await?;
            // Claim the root and name before checking or changing any files.
            sqlx::query_with(sql, args)
                .execute(&mut *tx)
                .await
                .map_err(edit_error)?;
            let (sql, args) = enrollment_insert(binding).build_sqlx(builder());
            sqlx::query_with(sqlx::AssertSqlSafe(sql), args)
                .execute(&mut *tx)
                .await?;
            root::initialize(path, RootMarkerId(binding.marker)).await?;
            tx.commit().await?;
        });
        Ok(())
    }

    pub(super) async fn enrollment_name(&self, id: Uuid) -> Result<Option<String>, RegistryError> {
        let mut select = Query::select();
        select
            .column("original_name")
            .from(LOCAL_ENROLLMENTS)
            .and_where(Expr::col("location_id").eq(id));
        with_pool!(self, select, |pool, sql, args| {
            Ok(sqlx::query_scalar_with(sql, args)
                .fetch_optional(pool)
                .await?)
        })
    }

    pub(super) async fn enrolled_locations(&self) -> Result<Vec<Location>, RegistryError> {
        let mut select = Query::select();
        select
            .columns(BINDING_COLUMNS.into_iter().chain(DETAIL_COLUMNS))
            .from(LOCATIONS)
            .and_where(
                Expr::col("bucket_binding")
                    .is_null()
                    .or(Expr::col("bucket_ready").eq(true)),
            )
            .order_by("name", sea_query::Order::Asc);
        with_pool!(self, select, |pool, sql, args| {
            let rows: Vec<Binding> = sqlx::query_as_with(sql, args).fetch_all(pool).await?;
            Ok(rows.into_iter().map(Binding::location).collect())
        })
    }

    pub(super) async fn remove_empty(&self, location: Location) -> Result<(), RegistryError> {
        let where_id = || Expr::col("location_id").eq(Uuid::from(location.id));
        let mut remove = Query::delete();
        let writes = Query::select()
            .column("write_id")
            .from("storage_writes")
            .and_where(where_id())
            .take();
        let initial = Query::select()
            .column("initial_location")
            .from("storage_installation")
            .take();
        remove
            .from_table(LOCATIONS)
            .and_where(Expr::col("id").eq(Uuid::from(location.id)))
            .and_where(Expr::col("revision").eq(location.revision.0))
            .and_where(Expr::col("id").not_in_subquery(initial))
            .and_where(Expr::exists(writes).not());
        with_pool!(self, remove, |pool, sql, args, builder| {
            let mut tx = pool.begin().await?;
            let mut clear = Query::delete();
            clear.from_table(LOCAL_ENROLLMENTS).and_where(where_id());
            let (clear_sql, clear_args) = clear.build_sqlx(builder());
            sqlx::query_with(sqlx::AssertSqlSafe(clear_sql), clear_args)
                .execute(&mut *tx)
                .await?;
            let result = sqlx::query_with(sql, args)
                .execute(&mut *tx)
                .await
                .map_err(edit_error)?;
            if result.rows_affected() != 1 {
                return Err(RegistryError::Conflict);
            }
            tx.commit().await?;
            Ok(())
        })
    }

    pub(super) async fn binding(&self, id: LocationId) -> Result<Binding, RegistryError> {
        let mut select = Query::select();
        select
            .columns(BINDING_COLUMNS.into_iter().chain(DETAIL_COLUMNS))
            .from(LOCATIONS)
            .and_where(Expr::col("id").eq(Uuid::from(id)));
        self.fetch(&select).await?.ok_or(RegistryError::Missing)
    }

    pub(super) async fn rename(
        &self,
        id: LocationId,
        revision: LocationRevision,
        name: &str,
    ) -> Result<Location, RegistryError> {
        let mut update = Query::update();
        update
            .table(LOCATIONS)
            .value("name", name)
            .value("name_key", name.to_lowercase())
            .value("revision", Uuid::new_v4())
            .and_where(Expr::col("id").eq(Uuid::from(id)))
            .and_where(Expr::col("revision").eq(revision.0))
            .and_where(
                Expr::col("bucket_binding")
                    .is_null()
                    .or(Expr::col("bucket_ready").eq(true)),
            )
            .returning(
                Query::returning().columns(BINDING_COLUMNS.into_iter().chain(DETAIL_COLUMNS)),
            );
        self.fetch(&update)
            .await?
            .map(Binding::location)
            .ok_or(RegistryError::Conflict)
    }

    async fn fetch(&self, query: &impl SqlxBinder) -> Result<Option<Binding>, RegistryError> {
        with_pool!(self, query, |pool, sql, args| {
            sqlx::query_as_with(sql, args)
                .fetch_optional(pool)
                .await
                .map_err(edit_error)
        })
    }
}

fn enrollment_insert(binding: &Binding) -> sea_query::InsertStatement {
    Query::insert()
        .into_table(LOCAL_ENROLLMENTS)
        .columns(["location_id", "original_name"])
        .values_panic([binding.id.into(), binding.name.as_str().into()])
        .take()
}

fn binding_insert(insert: &mut sea_query::InsertStatement, binding: &Binding) {
    insert
        .into_table(LOCATIONS)
        .columns(BINDING_COLUMNS.into_iter().chain([
            "name_key",
            "bucket_binding",
            "bucket_credentials",
        ]))
        .values_panic([
            binding.id.into(),
            binding.name.as_str().into(),
            binding.revision.into(),
            binding.root_key.as_str().into(),
            binding.marker.into(),
            binding.name.to_lowercase().into(),
            binding.bucket_binding.clone().into(),
            binding.bucket_credentials.clone().into(),
        ]);
}

fn edit_error(error: sqlx::Error) -> RegistryError {
    if error
        .as_database_error()
        .is_some_and(|e| e.is_unique_violation() || e.is_foreign_key_violation())
    {
        RegistryError::Conflict
    } else {
        RegistryError::Database(error)
    }
}
