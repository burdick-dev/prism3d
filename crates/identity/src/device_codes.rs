//! Codes that add a passkey to a profile that already exists (ADR 0004): "Add a device" codes a
//! person makes for their own profile, and personal recovery codes. Only a hash
//! of each is kept, and a code is gone once used.

use chrono::{DateTime, Utc};
use sqlx::{PgPool, PgTransaction};
use uuid::Uuid;

use super::profiles::code_hash;
use super::profiles::new_code;

/// What a code adds a passkey for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// Another device of the person who made it. Ends after ten minutes.
    Device,
    /// A personal backup, valid until rotated, revoked or consumed.
    Recovery,
}

impl Kind {
    fn name(self) -> &'static str {
        match self {
            Kind::Device => "device",
            Kind::Recovery => "recovery",
        }
    }
}

/// A code just made. Shown once.
#[derive(serde::Serialize)]
pub struct Made {
    pub code: String,
    pub expires_at: Option<DateTime<Utc>>,
}

/// The host must verify the credential owner and hold their profile for update
/// on this transaction so replacement is atomic.
pub async fn make(
    change: &mut PgTransaction<'_>,
    kind: Kind,
    profile: Uuid,
) -> Result<Made, sqlx::Error> {
    let code = match kind {
        Kind::Device => new_code(),
        Kind::Recovery => {
            sqlx::query("delete from join_codes where kind='recovery' and for_profile=$1")
                .bind(profile)
                .execute(&mut **change)
                .await?;
            format!("{}-{}", new_code(), new_code())
        }
    };
    let expires_at = sqlx::query_scalar(
        "insert into join_codes (id, code_hash, kind, expires_at, created_by, for_profile) \
         values ($1, $2, $3, case when $3='device' then clock_timestamp() + interval '10 minutes' end,
                 $4, $4) returning expires_at",
    )
    .bind(Uuid::new_v4())
    .bind(code_hash(&code))
    .bind(kind.name())
    .bind(profile)
    .fetch_one(&mut **change)
    .await?;
    Ok(Made { code, expires_at })
}

/// A code that is still good, with the profile it adds a passkey to.
pub struct Good {
    pub id: Uuid,
    pub profile: Uuid,
    pub name: String,
}

/// The device or recovery code `code` names, while it is still good, without using it up.
pub async fn good(pool: &PgPool, code: &str) -> Result<Option<Good>, sqlx::Error> {
    let row: Option<(Uuid, Uuid, String)> = sqlx::query_as(
        "select c.id, p.id, p.name from join_codes c join profiles p on p.id = c.for_profile \
         where c.code_hash=$1 and c.kind in ('device','recovery') and not p.suspended
         and (c.kind='recovery' or c.expires_at > clock_timestamp())",
    )
    .bind(code_hash(code))
    .fetch_optional(pool)
    .await?;
    Ok(row.map(|(id, profile, name)| Good { id, profile, name }))
}

/// The host locks the active profile and enrolls the new key in this transaction.
/// Return the consumed purpose; an expired or already used code grants nothing.
pub async fn use_up(
    change: &mut PgTransaction<'_>,
    id: Uuid,
    profile: Uuid,
) -> Result<Option<Kind>, sqlx::Error> {
    let recovery: Option<bool> = sqlx::query_scalar(
        "delete from join_codes where id = $1 and for_profile = $2 \
         and (kind='recovery' or (kind='device' and expires_at > clock_timestamp()))
         returning kind='recovery'",
    )
    .bind(id)
    .bind(profile)
    .fetch_optional(&mut **change)
    .await?;
    Ok(recovery.map(|recover| {
        if recover {
            Kind::Recovery
        } else {
            Kind::Device
        }
    }))
}
