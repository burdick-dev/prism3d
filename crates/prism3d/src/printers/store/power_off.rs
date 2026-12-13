//! Check that a fresh power-off report came from the connection the printer still has.

use sqlx::PgConnection;

use super::Connection;

pub(in crate::printers) async fn lock_current(
    tx: &mut PgConnection,
    printer: &Connection,
) -> sqlx::Result<bool> {
    sqlx::query_scalar::<_, bool>(
        "select true from printers
         where id = $1 and protocol = $2 and address = $3
           and nullif(btrim(access_token), '') is not distinct from $4
           and access_user is not distinct from $5
           and serial is not distinct from $6
         for share",
    )
    .bind(printer.id)
    .bind(printer.protocol.as_str())
    .bind(&printer.address)
    .bind(&printer.token)
    .bind(&printer.username)
    .bind(&printer.serial)
    .fetch_optional(tx)
    .await
    .map(|found| found.is_some())
}
