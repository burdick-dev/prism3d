//! Passkeys as the database keeps them (ADR 0004).

use sqlx::PgConnection;
use sqlx::PgPool;
use sqlx::types::Json;
use uuid::Uuid;
use webauthn_rs::prelude::AuthenticationResult;
use webauthn_rs::prelude::CredentialID;
use webauthn_rs::prelude::Passkey;

use super::cookie::Way;

/// True while passkey `id` is still on `profile`.
pub async fn passkey_of(pool: &PgPool, id: Uuid, profile: Uuid) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar("select exists (select 1 from passkeys where id = $1 and profile_id = $2)")
        .bind(id)
        .bind(profile)
        .fetch_one(pool)
        .await
}

/// The credential ids of every passkey on `profile`, so a device that holds one is not asked to
/// make another, which would replace it there.
pub async fn credential_ids(
    pool: &PgPool,
    profile: Uuid,
) -> Result<Vec<CredentialID>, sqlx::Error> {
    let ids: Vec<Vec<u8>> =
        sqlx::query_scalar("select credential_id from passkeys where profile_id = $1")
            .bind(profile)
            .fetch_all(pool)
            .await?;
    Ok(ids.into_iter().collect())
}

/// Hold the exact credential after locking its profile. A configured
/// provider cannot go while the service runs, but the link can.
pub async fn hold_way(
    change: &mut PgConnection,
    way: Way,
    profile: Uuid,
) -> Result<bool, sqlx::Error> {
    let held: Option<Uuid> =
        match way {
            Way::Passkey(id) => {
                sqlx::query_scalar(
                    "select id from passkeys where id = $1 and profile_id = $2 for share",
                )
                .bind(id)
                .bind(profile)
                .fetch_optional(change)
                .await?
            }
            Way::Linked { link, .. } => sqlx::query_scalar(
                "select link_id from profile_sign_ins where link_id=$1 and profile_id=$2 for share",
            )
            .bind(link)
            .bind(profile)
            .fetch_optional(change)
            .await?,
        };
    Ok(held.is_some())
}

/// A passkey found by the credential id a browser sent, with the profile it is on.
pub struct Stored {
    pub id: Uuid,
    pub profile: Uuid,
    pub passkey: Passkey,
}

pub async fn by_credential(
    pool: &PgPool,
    credential: &[u8],
) -> Result<Option<Stored>, sqlx::Error> {
    let row: Option<(Uuid, Uuid, Json<Passkey>)> =
        sqlx::query_as("select id, profile_id, credential from passkeys where credential_id = $1")
            .bind(credential)
            .fetch_optional(pool)
            .await?;
    Ok(row.map(|(id, profile, passkey)| Stored {
        id,
        profile,
        passkey: passkey.0,
    }))
}

/// Records a sign-in with passkey `id`: when it happened, and the counter the passkey reported.
/// The saved passkey is held and read again first, so two sign-ins at once keep the higher counter.
pub async fn used(
    pool: &PgPool,
    id: Uuid,
    profile: Uuid,
    result: &AuthenticationResult,
) -> Result<Option<i64>, sqlx::Error> {
    let mut change = pool.begin().await?;
    super::permissions::confirm(&mut change, profile).await?;
    let saved: Option<(Json<Passkey>, i64)> = sqlx::query_as(
        "select k.credential, p.access_version from profiles p
         join passkeys k on k.profile_id=p.id
         where k.id=$1 and p.id=$2 and not p.suspended for share of p for update of k",
    )
    .bind(id)
    .bind(profile)
    .fetch_optional(&mut *change)
    .await?;
    let Some((Json(mut passkey), version)) = saved else {
        return Ok(None);
    };
    passkey.update_credential(result);
    sqlx::query("update passkeys set credential = $2, last_used_at = now() where id = $1")
        .bind(id)
        .bind(Json(&passkey))
        .execute(&mut *change)
        .await?;
    change.commit().await?;
    Ok(Some(version))
}

/// Adds `passkey` to `profile` with its label, and returns its id.
pub async fn add(
    change: &mut PgConnection,
    profile: Uuid,
    passkey: &Passkey,
    label: &str,
) -> Result<Uuid, sqlx::Error> {
    let id = Uuid::new_v4();
    sqlx::query(
        "insert into passkeys (id, profile_id, credential_id, credential, label) \
         values ($1, $2, $3, $4, $5)",
    )
    .bind(id)
    .bind(profile)
    .bind(passkey.cred_id().as_ref() as &[u8])
    .bind(Json(passkey))
    .bind(label)
    .execute(change)
    .await?;
    Ok(id)
}
