use prism3d_contracts::host::configuration_v1::SourceId;
use sqlx::{PgConnection, PgPool};
use uuid::Uuid;

use super::Binding;
use crate::{Failure, Mode};

pub(super) enum Visibility {
    All,
    Shared(SourceId),
    Release(SourceId),
}

pub(super) enum SourceFence {
    Shared,
    Held,
}

pub(super) async fn list(
    pool: &PgPool,
    visibility: Visibility,
) -> Result<Vec<Binding>, sqlx::Error> {
    // Only admins need to see dormant bindings so they can unlink them.
    let (all, source, address) = match visibility {
        Visibility::All => (true, None, None),
        Visibility::Release(source) => (false, Some(Uuid::from(source)), None),
        Visibility::Shared(source) => {
            let address: Option<String> =
                sqlx::query_scalar("select url from home_assistant_source where source_id = $1")
                    .bind(Uuid::from(source))
                    .fetch_optional(pool)
                    .await?;
            let Some(address) = address else {
                return Ok(Vec::new());
            };
            (false, Some(Uuid::from(source)), Some(address))
        }
    };
    sqlx::query_as(
        "select b.place_id, p.code as place, b.revision, b.device_id, b.device_name, b.source, \
         b.source_id, b.humidity, b.temperature, b.power, b.energy \
         from place_climate_bindings b join places p on p.id = b.place_id \
         where $1 or (b.source_id = $2 and ($3::text is null or b.source = $3)) \
         order by p.code, b.device_id",
    )
    .bind(all)
    .bind(source)
    .bind(address)
    .fetch_all(pool)
    .await
}

async fn check_assignment(
    change: &mut PgConnection,
    mode: Mode,
    binding: &Binding,
    source: SourceFence,
) -> Result<(), Failure> {
    // Serialize assignments at this place so two devices can't claim the same entity
    // under different roles. The partial unique indexes protect the roles themselves.
    let kind: Option<String> =
        sqlx::query_scalar("select kind from places where id = $1 for no key update")
            .bind(binding.place_id)
            .fetch_optional(&mut *change)
            .await?;
    let device = &binding.device;
    let kind = kind.ok_or_else(crate::places::no_place)?;
    device.entities.validate_place(mode, &kind)?;

    if matches!(source, SourceFence::Shared) {
        // A shared release keeps the equivalent source hold in the local transaction.
        let matches = sqlx::query_scalar(
            "select true from home_assistant_source where url = $1 and source_id = $2 for share",
        )
        .bind(&device.source)
        .bind(device.source_id)
        .fetch_optional(&mut *change)
        .await?;
        if matches != Some(true) {
            return Err(Failure::HomeAssistantSourceChanged);
        }
    }

    let claimed: bool = sqlx::query_scalar(
        "select exists (select from place_climate_bindings \
         where place_id = $1 and device_id <> $2 and source_id = $3 \
         and array[humidity, temperature, power, energy] && $4)",
    )
    .bind(binding.place_id)
    .bind(&device.device_id)
    .bind(device.source_id)
    .bind(device.entities.ids())
    .fetch_one(change)
    .await?;
    if claimed {
        return Err(Failure::Conflict(
            "This sensor is already linked to this place.".into(),
        ));
    }
    Ok(())
}

pub(super) async fn save(
    change: &mut PgConnection,
    mode: Mode,
    binding: &Binding,
    expected_revision: Option<Uuid>,
    source: SourceFence,
) -> Result<(), Failure> {
    check_assignment(change, mode, binding, source).await?;
    let device = &binding.device;
    // An edit may update an existing revision, but must never recreate a removed binding.
    let statement = if expected_revision.is_some() {
        "update place_climate_bindings \
         set device_name = $3, humidity = $6, temperature = $7, power = $8, energy = $9, revision = $10 \
         where place_id = $1 and device_id = $2 and source = $4 and source_id = $5 and revision = $11"
    } else {
        "insert into place_climate_bindings as current \
             (place_id, device_id, device_name, source, source_id, humidity, temperature, power, energy, revision) \
         values ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10) \
         on conflict (place_id, device_id) do update set \
             device_name = excluded.device_name, humidity = excluded.humidity, \
             temperature = excluded.temperature, power = excluded.power, energy = excluded.energy, \
             revision = excluded.revision \
         where current.source = excluded.source and current.source_id = excluded.source_id"
    };
    let mut query = sqlx::query(statement)
        .bind(binding.place_id)
        .bind(&device.device_id)
        .bind(&device.device_name)
        .bind(&device.source)
        .bind(device.source_id)
        .bind(&device.entities.humidity)
        .bind(&device.entities.temperature)
        .bind(&device.entities.power)
        .bind(&device.entities.energy)
        .bind(binding.revision);
    if let Some(revision) = expected_revision {
        query = query.bind(revision);
    }
    let result = query.execute(change).await.map_err(|error| {
        if error
            .as_database_error()
            .is_some_and(|db| db.is_unique_violation())
        {
            Failure::Conflict("Another device already supplies this reading at this place.".into())
        } else {
            Failure::Database(error)
        }
    })?;
    if result.rows_affected() == 0 {
        let reason = if expected_revision.is_some() {
            "This sensor binding changed. Open it again to review the current assignments."
        } else {
            "This device is linked to a different source. Unlink it first."
        };
        return Err(Failure::Conflict(reason.into()));
    }
    Ok(())
}

/// Returns false when a different revision remains at this place.
pub(super) async fn remove(
    change: &mut PgConnection,
    place_id: Uuid,
    revision: Uuid,
) -> sqlx::Result<bool> {
    let removed =
        sqlx::query("delete from place_climate_bindings where place_id = $1 and revision = $2")
            .bind(place_id)
            .bind(revision)
            .execute(&mut *change)
            .await?;
    if removed.rows_affected() > 0 {
        return Ok(true);
    }
    // A no-op is idempotent only if there is no binding left. Never delete after this read.
    sqlx::query_scalar(
        "select not exists (select 1 from place_climate_bindings where place_id = $1)",
    )
    .bind(place_id)
    .fetch_one(change)
    .await
}
