use sqlx::PgPool;
use test_support::Postgres;
use uuid::Uuid;

pub(crate) const SOURCE: Uuid = Uuid::from_u128(1);
pub(crate) const REVISION: Uuid = Uuid::from_u128(2);
pub(crate) const PLACE: Uuid = Uuid::from_u128(3);
pub(crate) const BINDING: Uuid = Uuid::from_u128(4);
pub(crate) const ADDRESS: &str = "http://fixture.invalid";

pub(crate) async fn shared_database() -> Postgres {
    let database = test_support::host_database().await;
    // The shared projection tests exercise the legacy adapter shape without
    // installing another owner's baseline into the Host database.
    sqlx::raw_sql(include_str!("shared_projection.sql"))
        .execute(&database.pool)
        .await
        .unwrap();
    database
}

pub(crate) async fn configure(pool: &PgPool, address: &str) {
    sqlx::query(
        "insert into home_assistant_connection (source_id, revision, url, access_token)
         values ($1, $2, $3, 'fixture')",
    )
    .bind(SOURCE)
    .bind(REVISION)
    .bind(address)
    .execute(pool)
    .await
    .unwrap();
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
