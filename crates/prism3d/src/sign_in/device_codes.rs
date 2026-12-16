//! Codes that add a passkey to a profile that already exists (ADR 0004): "Add a device" codes a
//! person makes for their own profile, and recovery codes someone makes for another's. Only a hash
//! of each is kept, and a code is gone once used.

use sqlx::PgConnection;
use sqlx::PgPool;
use sqlx::types::chrono::DateTime;
use sqlx::types::chrono::Utc;
use uuid::Uuid;

use super::profiles::code_hash;
use super::profiles::new_code;

/// What a code adds a passkey for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// Another device of the person who made it. Ends after ten minutes.
    Device,
    /// Someone who lost every passkey. Ends after a day.
    Recovery,
}

impl Kind {
    fn name(self) -> &'static str {
        match self {
            Kind::Device => "device",
            Kind::Recovery => "recovery",
        }
    }

    fn minutes(self) -> i32 {
        match self {
            Kind::Device => 10,
            Kind::Recovery => 24 * 60,
        }
    }
}

/// A code just made. Shown once.
pub struct Made {
    pub code: String,
    pub expires_at: DateTime<Utc>,
}

/// Makes a code of `kind` for `profile`, made by `maker`. Removing either profile withdraws it.
pub async fn make(
    change: &mut PgConnection,
    kind: Kind,
    profile: Uuid,
    maker: Uuid,
) -> Result<Made, sqlx::Error> {
    let code = new_code();
    let expires_at = sqlx::query_scalar(
        "insert into join_codes (id, code_hash, kind, expires_at, created_by, for_profile) \
         values ($1, $2, $3, now() + make_interval(mins => $4), $5, $6) returning expires_at",
    )
    .bind(Uuid::new_v4())
    .bind(code_hash(&code))
    .bind(kind.name())
    .bind(kind.minutes())
    .bind(maker)
    .bind(profile)
    .fetch_one(change)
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
         where c.code_hash = $1 and c.kind in ('device', 'recovery') and c.expires_at > now()",
    )
    .bind(code_hash(code))
    .fetch_optional(pool)
    .await?;
    Ok(row.map(|(id, profile, name)| Good { id, profile, name }))
}

/// Uses up code `id` for `profile`. False when it was used, ended or withdrawn first, or its
/// profile was removed.
pub async fn use_up(
    change: &mut PgConnection,
    id: Uuid,
    profile: Uuid,
) -> Result<bool, sqlx::Error> {
    let used: Option<Uuid> = sqlx::query_scalar(
        "delete from join_codes where id = $1 and for_profile = $2 \
         and kind in ('device', 'recovery') and expires_at > now() returning id",
    )
    .bind(id)
    .bind(profile)
    .fetch_optional(change)
    .await?;
    Ok(used.is_some())
}
