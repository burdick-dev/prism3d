use std::path::PathBuf;

use prism3d_contracts::storage::objects_v1::LocationId;
use sea_query::{Expr, ExprTrait, PostgresQueryBuilder, Query, SqliteQueryBuilder};
use sea_query_sqlx::SqlxBinder;
use sqlx::{PgPool, SqlitePool};
use uuid::Uuid;

use super::{Location, LocationRevision, RegistryError, root};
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
}

impl Binding {
    pub(super) fn location(self) -> Location {
        Location {
            id: self.id.into(),
            name: self.name,
            revision: LocationRevision(self.revision),
        }
    }
}

const LOCATIONS: &str = "storage_locations";
const BINDING_COLUMNS: [&str; 5] = ["id", "name", "revision", "root_key", "marker"];
const BUCKET_COLUMNS: [&str; 3] = ["bucket_binding", "bucket_credentials", "bucket_ready"];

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
mod writes;
pub(super) use writes::{Budget, Disposition, State, Write};

impl Store {
    pub(super) async fn register(
        &self,
        binding: Binding,
        path: PathBuf,
    ) -> Result<Location, RegistryError> {
        let mut insert = Query::insert();
        binding_insert(&mut insert, &binding);
        with_pool!(self, insert, |pool, sql, args| {
            let mut tx = pool.begin().await?;
            // Claim the root key and name before touching the directory. If
            // initialization fails, dropping the transaction rolls back the row.
            sqlx::query_with(sql, args)
                .execute(&mut *tx)
                .await
                .map_err(edit_error)?;
            root::initialize(path, RootMarkerId(binding.marker)).await?;
            tx.commit().await?;
        });
        Ok(binding.location())
    }

    pub(super) async fn binding(&self, id: LocationId) -> Result<Binding, RegistryError> {
        let mut select = Query::select();
        select
            .columns(BINDING_COLUMNS.into_iter().chain(BUCKET_COLUMNS))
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
                Query::returning().columns(BINDING_COLUMNS.into_iter().chain(BUCKET_COLUMNS)),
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
        .is_some_and(|e| e.is_unique_violation())
    {
        RegistryError::Conflict
    } else {
        RegistryError::Database(error)
    }
}
