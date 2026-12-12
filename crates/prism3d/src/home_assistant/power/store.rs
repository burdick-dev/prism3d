//! Store printer power assignments, guarded by the printer and the validated HA address.

use sqlx::PgPool;
use uuid::Uuid;

use super::Binding;
use crate::home_assistant::store::is_power_source_violation;

pub(super) async fn list(
    pool: &PgPool,
    connection_url: Option<&str>,
) -> sqlx::Result<Vec<Binding>> {
    sqlx::query_as(
        "select printer_id, device_id, device_name, plug_state, power, energy
         from printer_power_bindings
         where $1::text is null or connection_url = $1
         order by printer_id",
    )
    .bind(connection_url)
    .fetch_all(pool)
    .await
}

pub(super) enum SaveError {
    PrinterMissing,
    ConnectionChanged,
    DeviceConflict,
    Database(sqlx::Error),
}

pub(super) async fn save(
    pool: &PgPool,
    connection_url: &str,
    binding: &Binding,
) -> Result<(), SaveError> {
    let result = sqlx::query(
        "insert into printer_power_bindings
         (printer_id, connection_url, device_id, device_name, plug_state, power, energy)
         values ($1, $2, $3, $4, $5, $6, $7)
         on conflict (printer_id) do update
         set device_name = excluded.device_name, plug_state = excluded.plug_state,
             power = excluded.power, energy = excluded.energy
         where printer_power_bindings.connection_url = excluded.connection_url
           and printer_power_bindings.device_id = excluded.device_id",
    )
    .bind(binding.printer_id)
    .bind(connection_url)
    .bind(&binding.device_id)
    .bind(&binding.device_name)
    .bind(&binding.entities.plug_state)
    .bind(&binding.entities.power)
    .bind(&binding.entities.energy)
    .execute(pool)
    .await
    .map_err(classify_save_error)?;
    if result.rows_affected() == 0 {
        return Err(SaveError::DeviceConflict);
    }
    Ok(())
}

fn classify_save_error(error: sqlx::Error) -> SaveError {
    if is_power_source_violation(&error) {
        SaveError::ConnectionChanged
    } else if error.as_database_error().and_then(|db| db.constraint())
        == Some("printer_power_bindings_printer_fk")
    {
        SaveError::PrinterMissing
    } else {
        SaveError::Database(error)
    }
}

pub(super) async fn detach(pool: &PgPool, printer_id: Uuid) -> sqlx::Result<()> {
    sqlx::query("delete from printer_power_bindings where printer_id = $1")
        .bind(printer_id)
        .execute(pool)
        .await?;
    Ok(())
}
