use sqlx::PgPool;
use uuid::Uuid;

use super::Binding;
use crate::Failure;

pub(super) async fn list(pool: &PgPool) -> Result<Vec<Binding>, sqlx::Error> {
    sqlx::query_as(
        "select b.place_id, p.code as place, b.revision, b.device_id, b.device_name, b.source, \
         b.source_id, b.humidity, b.temperature \
         from place_climate_bindings b join places p on p.id = b.place_id order by p.code",
    )
    .fetch_all(pool)
    .await
}

pub(super) async fn save(
    pool: &PgPool,
    binding: &Binding,
    expected_revision: Option<Uuid>,
) -> Result<(), Failure> {
    let mut change = pool.begin().await?;
    // The place must stay eligible until the write commits. Its deletion then cascades.
    let kind: Option<String> =
        sqlx::query_scalar("select kind from places where id = $1 for share")
            .bind(binding.place_id)
            .fetch_optional(&mut *change)
            .await?;
    let kind = kind.ok_or_else(crate::places::no_place)?;
    if !matches!(kind.as_str(), "shelf" | "cabinet" | "ams" | "external") {
        return Err(Failure::Refused(
            "Choose a shelf, cabinet, AMS unit, or external holder for a climate sensor.".into(),
        ));
    }

    let device = &binding.device;
    // Lock the published connection row through the commit so a switch cannot overtake this save.
    let source: Option<(String, Uuid)> =
        sqlx::query_as("select url, source_id from home_assistant_source for share")
            .fetch_optional(&mut *change)
            .await?;
    if !source.is_some_and(|(url, id)| url == device.source && id == device.source_id) {
        return Err(Failure::HomeAssistantSourceChanged);
    }

    // An edit may update an existing revision, but must never recreate a removed binding.
    let statement = if expected_revision.is_some() {
        "update place_climate_bindings \
         set device_name = $3, humidity = $6, temperature = $7, revision = $8 \
         where place_id = $1 and device_id = $2 and source = $4 and source_id = $5 and revision = $9"
    } else {
        "insert into place_climate_bindings as current \
             (place_id, device_id, device_name, source, source_id, humidity, temperature, revision) \
         values ($1, $2, $3, $4, $5, $6, $7, $8) \
         on conflict (place_id) do update set \
             device_name = excluded.device_name, humidity = excluded.humidity, \
             temperature = excluded.temperature, revision = excluded.revision \
         where current.device_id = excluded.device_id and current.source = excluded.source \
             and current.source_id = excluded.source_id"
    };
    let mut query = sqlx::query(statement)
        .bind(binding.place_id)
        .bind(&device.device_id)
        .bind(&device.device_name)
        .bind(&device.source)
        .bind(device.source_id)
        .bind(&device.entities.humidity)
        .bind(&device.entities.temperature)
        .bind(binding.revision);
    if let Some(revision) = expected_revision {
        query = query.bind(revision);
    }
    let result = query.execute(&mut *change).await?;
    if result.rows_affected() == 0 {
        let reason = if expected_revision.is_some() {
            "This sensor binding changed. Open it again to review the current assignments."
        } else {
            "This place already has a different climate sensor. Unlink it first."
        };
        return Err(Failure::Conflict(reason.into()));
    }
    change.commit().await?;
    Ok(())
}

/// Returns false when a different revision remains at this place.
pub(super) async fn remove(pool: &PgPool, place_id: Uuid, revision: Uuid) -> sqlx::Result<bool> {
    let removed =
        sqlx::query("delete from place_climate_bindings where place_id = $1 and revision = $2")
            .bind(place_id)
            .bind(revision)
            .execute(pool)
            .await?;
    if removed.rows_affected() > 0 {
        return Ok(true);
    }
    // A no-op is idempotent only if there is no binding left. Never delete after this read.
    sqlx::query_scalar(
        "select not exists (select 1 from place_climate_bindings where place_id = $1)",
    )
    .bind(place_id)
    .fetch_one(pool)
    .await
}
