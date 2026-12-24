use prism3d_host_db::{Read, Transaction, query_read, query_tx};
use sea_query::{LockType, Query};

use crate::database::lock;

pub async fn required(db: Read<'_, '_>) -> Result<bool, sqlx::Error> {
    let select = Query::select()
        .column("required")
        .from("sign_in_policy")
        .take();
    query_read!(db, select, query_scalar_with, fetch_one)
}

/// Keep the sign-in policy stable through the caller's operation.
///
/// # Errors
/// Returns a database error if reading or locking the singleton fails.
pub async fn hold_sign_in_required(db: &mut Transaction<'_>) -> Result<bool, sqlx::Error> {
    let mut select = Query::select()
        .column("required")
        .from("sign_in_policy")
        .take();
    lock(&mut select, db.engine(), LockType::Share);
    query_tx!(db, select, query_scalar_with, fetch_one)
}

pub async fn set_required(tx: &mut Transaction<'_>, required: bool) -> Result<(), sqlx::Error> {
    let update = Query::update()
        .table("sign_in_policy")
        .value("required", required)
        .take();
    query_tx!(tx, update, query_with, execute)?;
    Ok(())
}
