use filament::place::PlaceKind;
use sqlx::PgPool;
use uuid::Uuid;

use super::Binding;
use crate::Failure;

pub(super) async fn list(pool: &PgPool) -> Result<Vec<Binding>, sqlx::Error> {
    sqlx::query_as(
        "select place_id, device_id, device_name, source, humidity, temperature \
         from place_climate_bindings order by place_id",
    )
    .fetch_all(pool)
    .await
}

pub(super) async fn save(pool: &PgPool, binding: &Binding) -> Result<(), Failure> {
    let mut change = pool.begin().await?;
    // The place must stay eligible until the write commits. Its deletion then cascades.
    let kind: Option<String> =
        sqlx::query_scalar("select kind from places where id = $1 for share")
            .bind(binding.place_id)
            .fetch_optional(&mut *change)
            .await?;
    let kind = kind.ok_or_else(|| Failure::NotFound("No place has that id.".into()))?;
    if !matches!(
        PlaceKind::parse(&kind),
        Some(PlaceKind::Shelf | PlaceKind::Cabinet)
    ) {
        return Err(Failure::Refused(
            "Climate sensors can only be linked to shelves and cabinets.".into(),
        ));
    }

    let device = &binding.device;
    // Check identity in the upsert to avoid overwriting another assignment under concurrent PUTs.
    let result = sqlx::query(
        "insert into place_climate_bindings as current \
             (place_id, device_id, device_name, source, humidity, temperature) \
         values ($1, $2, $3, $4, $5, $6) \
         on conflict (place_id) do update set \
             device_name = excluded.device_name, humidity = excluded.humidity, \
             temperature = excluded.temperature \
         where current.device_id = excluded.device_id and current.source = excluded.source",
    )
    .bind(binding.place_id)
    .bind(&device.device_id)
    .bind(&device.device_name)
    .bind(&device.source)
    .bind(&device.entities.humidity)
    .bind(&device.entities.temperature)
    .execute(&mut *change)
    .await?;
    if result.rows_affected() == 0 {
        return Err(Failure::Conflict(
            "This place already has a different climate sensor. Unlink it first.".into(),
        ));
    }
    change.commit().await?;
    Ok(())
}

pub(super) async fn remove(pool: &PgPool, place_id: Uuid) -> Result<(), sqlx::Error> {
    sqlx::query("delete from place_climate_bindings where place_id = $1")
        .bind(place_id)
        .execute(pool)
        .await?;
    Ok(())
}
