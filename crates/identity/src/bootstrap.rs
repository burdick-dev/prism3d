//! The deployment nominates an existing identity. Only a successful fresh
//! authentication of that identity can finish an upgrade, never a session.
use serde::Serialize;
use sqlx::{PgConnection, PgPool, PgTransaction};
use uuid::Uuid;

use crate::PermissionError as Error;
use crate::profiles::{code_hash, new_code};

#[derive(Serialize, sqlx::FromRow)]
pub struct Profile {
    id: Uuid,
    name: String,
    workshop_role: String,
    suspended: bool,
    printer_ids: Option<Vec<Uuid>>,
    nominated: bool,
}

/// Deployment-local review only. Never expose the roster to an open workshop.
pub async fn roster(pool: &PgPool) -> Result<Vec<Profile>, Error> {
    Ok(sqlx::query_as(
        "select id, name, workshop_role, suspended, printer_ids,
                exists(select from workshop_admin_bootstrap where nominee=p.id) as nominated
         from profiles p order by id",
    )
    .fetch_all(pool)
    .await?)
}

/// Explicit one-time upgrade nomination. A membership change invalidates the
/// choice rather than silently electing a different profile.
pub async fn nominate(pool: &PgPool, profile: Uuid) -> Result<(), Error> {
    let mut tx = pool.begin().await?;
    freeze_roster(&mut tx).await?;
    let result = sqlx::query(
        "update workshop_admin_bootstrap
         set nominee=$1, roster=array(select id from profiles order by id)
         where exists(select from profiles where id=$1 and not suspended)
           and not exists(select from profiles where workshop_role='admin')",
    )
    .bind(profile)
    .execute(&mut *tx)
    .await?;
    if result.rows_affected() != 1 {
        return Err(Error::Conflict);
    }
    tx.commit().await?;
    Ok(())
}

async fn freeze_roster(db: &mut PgConnection) -> Result<(), sqlx::Error> {
    sqlx::query("lock table profiles in share row exclusive mode")
        .execute(db)
        .await?;
    Ok(())
}

/// Called only inside the transaction verifying an existing provider link
/// or passkey. A changed roster leaves the workshop pending for fresh review.
pub async fn confirm(tx: &mut PgTransaction<'_>, profile: Uuid) -> Result<(), sqlx::Error> {
    let db = &mut **tx;
    let nominated: bool =
        sqlx::query_scalar("select exists(select from workshop_admin_bootstrap where nominee=$1)")
            .bind(profile)
            .fetch_one(&mut *db)
            .await?;
    if !nominated {
        return Ok(());
    }
    freeze_roster(db).await?;
    let confirmed = sqlx::query(
        "delete from workshop_admin_bootstrap where nominee=$1
         and roster=array(select id from profiles order by id)
         and exists(select from profiles where id=$1 and not suspended)
         and not exists(select from profiles where workshop_role='admin')",
    )
    .bind(profile)
    .execute(&mut *db)
    .await?;
    if confirmed.rows_affected() == 1 {
        sqlx::query(
            "update profiles set workshop_role='admin', printer_ids=null,
             access_version=access_version+1 where id=$1",
        )
        .bind(profile)
        .execute(&mut *db)
        .await?;
        sqlx::query("delete from join_codes where for_profile=$1 or kind='admin_recovery'")
            .bind(profile)
            .execute(db)
            .await?;
    }
    Ok(())
}

/// Explicit deployment recovery creates a NEW Admin. No existing profile,
/// private connection or project membership changes hands.
pub async fn recovery_code(pool: &PgPool) -> Result<String, Error> {
    let mut tx = pool.begin().await?;
    sqlx::query("lock table join_codes in share row exclusive mode")
        .execute(&mut *tx)
        .await?;
    let empty: bool = sqlx::query_scalar("select not exists(select from profiles)")
        .fetch_one(&mut *tx)
        .await?;
    if empty {
        return Err(Error::Conflict);
    }
    sqlx::query("delete from join_codes where kind='admin_recovery'")
        .execute(&mut *tx)
        .await?;
    let code = new_code();
    sqlx::query(
        "insert into join_codes(id,code_hash,kind,expires_at)
         values (gen_random_uuid(),$1,'admin_recovery',clock_timestamp()+interval '10 minutes')",
    )
    .bind(code_hash(&code))
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(code)
}
