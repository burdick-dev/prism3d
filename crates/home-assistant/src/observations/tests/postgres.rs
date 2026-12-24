use prism3d_host_db::Pool;
use sqlx::PgPool;
use test_support::Postgres;

use super::{BINDING, PLACE, SOURCE};

pub(crate) struct SharedDatabase {
    pub(crate) pool: Pool,
    native: Postgres,
}

impl SharedDatabase {
    pub(crate) fn postgres(&self) -> &PgPool {
        &self.native.pool
    }
}

pub(crate) async fn shared_database() -> SharedDatabase {
    let database = test_support::host_database().await;
    // The shared projection tests exercise the legacy adapter shape without
    // installing another owner's baseline into the Host database.
    sqlx::raw_sql(include_str!("shared_projection.sql"))
        .execute(&database.pool)
        .await
        .unwrap();
    SharedDatabase {
        pool: Pool::Postgres(database.pool.clone()),
        native: database,
    }
}

pub(crate) async fn bind_meter(pool: &PgPool, address: &str) {
    sqlx::query("insert into places (id, kind, name) values ($1, 'dryer', 'Fixture dryer')")
        .bind(PLACE)
        .execute(pool)
        .await
        .unwrap();
    sqlx::query(
        "insert into place_climate_bindings (place_id, device_id, device_name, revision, source,
            source_id, power) values ($1, 'meter', 'Fixture meter', $2, $3, $4, 'sensor.watts')",
    )
    .bind(PLACE)
    .bind(BINDING)
    .bind(address)
    .bind(SOURCE)
    .execute(pool)
    .await
    .unwrap();
}
