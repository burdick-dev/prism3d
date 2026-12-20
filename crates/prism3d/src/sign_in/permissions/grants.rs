use axum::http::HeaderMap;
use sqlx::PgConnection;
use uuid::Uuid;

use super::{Action, Error, hold};
use crate::app::AppState;
use crate::sign_in::{people, relying_party, session};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Grant {
    Admin,
    /// None includes future local printers. An empty list includes none.
    Member(Option<Vec<Uuid>>),
    Suspended,
}

/// Lock the same ordered roster as profile removal. Never count a suspended
/// Admin, a removed issuer or a passkey unavailable at the workshop address.
pub(in crate::sign_in) async fn can_remove(
    db: &mut PgConnection,
    target: Uuid,
    passkeys: bool,
    issuers: &[String],
) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar(
        "select exists(
           select from profiles p where p.id<>$1 and not p.suspended
             and p.workshop_role='admin'
             and (($2 and exists(select from passkeys where profile_id=p.id))
                  or exists(select from profile_sign_ins
                     where profile_id=p.id and issuer=any($3))))",
    )
    .bind(target)
    .bind(passkeys)
    .bind(issuers)
    .fetch_one(db)
    .await
}

/// The server-side People write. No grant, role or identity from the
/// browser is trusted as proof of the caller's authority.
pub async fn change(
    state: &AppState,
    headers: &HeaderMap,
    target: Uuid,
    expected_version: i64,
    grant: Grant,
) -> Result<(), Error> {
    let caller = session::current_session(state, headers)
        .await
        .ok_or(Error::Denied)?;
    let mut tx = state.pool.begin().await?;
    sqlx::query("select id from profiles order by id for update")
        .execute(&mut *tx)
        .await?;
    if !hold(&mut tx, &caller, Action::Administer).await? {
        return Err(Error::Denied);
    }
    if grant != Grant::Admin
        && !can_remove(
            &mut tx,
            target,
            relying_party::relying_party(&state.public_url).is_some(),
            &people::issuers(&state.providers),
        )
        .await?
    {
        return Err(Error::LastAdmin);
    }
    save(&mut tx, target, expected_version, grant).await?;
    tx.commit().await?;
    Ok(())
}

async fn save(
    db: &mut PgConnection,
    target: Uuid,
    expected_version: i64,
    grant: Grant,
) -> Result<(), Error> {
    let (role, printers, suspended) = match grant {
        Grant::Admin => ("admin", None, false),
        Grant::Member(ids) => ("member", ids, false),
        Grant::Suspended => ("member", Some(Vec::new()), true),
    };
    let changed = sqlx::query(
        "update profiles set workshop_role=$2, printer_ids=$3, suspended=$4,
                access_version=access_version+1 where id=$1 and access_version=$5",
    )
    .bind(target)
    .bind(role)
    .bind(printers)
    .bind(suspended)
    .bind(expected_version)
    .execute(&mut *db)
    .await?;
    if changed.rows_affected() != 1 {
        return Err(Error::Conflict);
    }
    sqlx::query("delete from join_codes where created_by=$1 or for_profile=$1")
        .bind(target)
        .execute(db)
        .await?;
    Ok(())
}
