//! The connected AI providers (ADR 0027). A connection belongs to the profile that made it, and only
//! that profile sees, uses or changes it; a confirmed local service with no key belongs to the
//! workshop, for every profile. A provider is only the connection: each profile chooses, for each
//! feature, a model from those its providers list.

use sqlx::PgConnection;
use sqlx::PgPool;
use sqlx::types::chrono::DateTime;
use sqlx::types::chrono::Utc;
use uuid::Uuid;

use super::key_check::still_current;
use super::provider::Kind;
use super::vault::Bound;
use super::vault::SettingsKey;

/// A provider as it is kept.
#[derive(Debug, Clone, sqlx::FromRow)]
pub struct Saved {
    pub id: Uuid,
    /// The profile the connection belongs to; none for the workshop's.
    #[sqlx(rename = "owner_id")]
    pub owner: Option<Uuid>,
    pub kind: Kind,
    pub address: Option<String>,
    pub confirmed_host: Option<String>,
    pub sealed_key: Option<Vec<u8>>,
    pub updated_at: DateTime<Utc>,
}

impl Saved {
    /// What its key is sealed for.
    pub fn bound(&self) -> Bound {
        Bound {
            id: self.id,
            owner: self.owner,
            kind: self.kind,
        }
    }
}

/// Whether a connection belongs to the workshop: an OpenAI-compatible service at a host confirmed
/// on the network, with no key. Any other is its owner's alone.
pub fn for_workshop(kind: Kind, confirmed_host: Option<&str>, has_key: bool) -> bool {
    kind == Kind::OpenaiCompatible && confirmed_host.is_some() && !has_key
}

/// What a save writes.
pub struct Writing<'a> {
    /// The profile a new connection belongs to; none for the workshop's.
    pub owner: Option<Uuid>,
    pub kind: Kind,
    pub address: Option<&'a str>,
    pub confirmed_host: Option<&'a str>,
    pub sealed_key: Option<&'a [u8]>,
    /// The settings key a new key was sealed with.
    pub sealed_by: Option<&'a SettingsKey>,
    /// Without a new key, whether the change was checked with the saved key, at the address it
    /// keeps. Another change that moves the provider meanwhile then refuses it.
    pub keeps_key: bool,
}

/// How a save ended. Nothing is written unless it is `Saved`.
#[derive(Debug)]
pub enum Outcome {
    Saved(Saved),
    /// No such provider.
    Missing,
    /// The same kind at the same address is already connected.
    Duplicate,
    /// A native provider would be left without a key.
    KeyNeeded,
    /// The new key was sealed with a settings key other than the one the database names.
    KeyMismatch,
    /// Another change saved the provider after the form was read, or moved it after this one was
    /// checked with its saved key.
    Changed,
}

macro_rules! columns {
    () => {
        "id, owner_id, kind, address, confirmed_host, sealed_key, updated_at"
    };
}

/// The providers `profile` may use, its own and the workshop's, in the order they were added.
pub async fn list(pool: &PgPool, profile: Uuid) -> Result<Vec<Saved>, sqlx::Error> {
    sqlx::query_as(concat!(
        "select ",
        columns!(),
        " from ai_providers where kind = any($1) and (owner_id = $2 or owner_id is null) ",
        "order by created_at, id"
    ))
    .bind(Kind::KNOWN)
    .bind(profile)
    .fetch_all(pool)
    .await
}

/// The provider `id`, if it is connected and `profile` may use it.
pub async fn one(pool: &PgPool, profile: Uuid, id: Uuid) -> Result<Option<Saved>, sqlx::Error> {
    sqlx::query_as(concat!(
        "select ",
        columns!(),
        " from ai_providers where id = $1 and kind = any($2) and (owner_id = $3 or owner_id is null)"
    ))
    .bind(id)
    .bind(Kind::KNOWN)
    .bind(profile)
    .fetch_optional(pool)
    .await
}

/// Connects a new provider as `id`, the id its key was sealed for.
pub async fn add(
    mut change: sqlx::PgTransaction<'_>,
    id: Uuid,
    writing: &Writing<'_>,
) -> Result<Outcome, sqlx::Error> {
    if let Some(refused) = key_needed(writing, writing.sealed_key) {
        return Ok(refused);
    }
    if let Some(refused) = refusal(&mut change, writing).await? {
        return Ok(refused);
    }
    let added: Option<Saved> = sqlx::query_as(concat!(
        "insert into ai_providers (id, owner_id, kind, address, confirmed_host, sealed_key) ",
        "values ($1, $2, $3, $4, $5, $6) on conflict do nothing returning ",
        columns!()
    ))
    .bind(id)
    .bind(writing.owner)
    .bind(writing.kind)
    .bind(writing.address)
    .bind(writing.confirmed_host)
    .bind(writing.sealed_key)
    .fetch_optional(&mut *change)
    .await?;
    change.commit().await?;
    Ok(added.map_or(Outcome::Duplicate, Outcome::Saved))
}

/// A write's outcome: saved, or a duplicate of a provider connected once.
fn written(saved: Result<Saved, sqlx::Error>) -> Result<Outcome, sqlx::Error> {
    match saved {
        Ok(saved) => Ok(Outcome::Saved(saved)),
        Err(sqlx::Error::Database(error)) if error.is_unique_violation() => Ok(Outcome::Duplicate),
        Err(error) => Err(error),
    }
}

/// Changes a provider `profile` may use. Without a new key, the one it has stays while its address
/// does. The row is locked first, so a key another change puts in meanwhile is never undone.
pub async fn change(
    mut change: sqlx::PgTransaction<'_>,
    profile: Uuid,
    id: Uuid,
    revision: DateTime<Utc>,
    writing: &Writing<'_>,
) -> Result<Outcome, sqlx::Error> {
    if let Some(refused) = refusal(&mut change, writing).await? {
        return Ok(refused);
    }
    let current: Option<Saved> = sqlx::query_as(concat!(
        "select ",
        columns!(),
        " from ai_providers where id = $1 and kind = any($2) ",
        "and (owner_id = $3 or owner_id is null) for update"
    ))
    .bind(id)
    .bind(Kind::KNOWN)
    .bind(profile)
    .fetch_optional(&mut *change)
    .await?;
    let current = match current {
        None => return Ok(Outcome::Missing),
        Some(current) if current.updated_at != revision || moved(&current, writing) => {
            return Ok(Outcome::Changed);
        }
        Some(current) => current,
    };
    let address_moves = current.address.as_deref() != writing.address;
    let sealed = kept_key(current, writing);
    // A native provider takes no address, so an edit keeps its key; the table refuses one without.
    let outcome = update(&mut change, id, writing, sealed).await?;
    if address_moves && matches!(outcome, Outcome::Saved(_)) {
        // Another address is another server: the models chosen on this one go.
        super::choices::store::forget(&mut change, id).await?;
    }
    change.commit().await?;
    Ok(outcome)
}

/// Whether the provider is no longer where the change was checked with its saved key.
fn moved(current: &Saved, writing: &Writing<'_>) -> bool {
    writing.keeps_key && current.address.as_deref() != writing.address
}

/// The key to keep: the new one, else the one the provider has while its address stays.
fn kept_key(current: Saved, writing: &Writing<'_>) -> Option<Vec<u8>> {
    match writing.sealed_key {
        Some(new) => Some(new.to_vec()),
        None if current.address.as_deref() == writing.address => current.sealed_key,
        None => None,
    }
}

async fn update(
    change: &mut PgConnection,
    id: Uuid,
    writing: &Writing<'_>,
    sealed: Option<Vec<u8>>,
) -> Result<Outcome, sqlx::Error> {
    let updated = sqlx::query_as(concat!(
        "update ai_providers set address = $2, confirmed_host = $3, sealed_key = $4, ",
        "updated_at = now() where id = $1 returning ",
        columns!()
    ))
    .bind(id)
    .bind(writing.address)
    .bind(writing.confirmed_host)
    .bind(sealed)
    .fetch_one(change)
    .await;
    written(updated)
}

/// Why a save that would keep `sealed` is refused, if it is.
/// A save that seals a key first holds the settings key's check value, before any provider row,
/// in the order the start-up check takes them, so the two never wait on each other.
pub(super) async fn refusal(
    change: &mut PgConnection,
    writing: &Writing<'_>,
) -> Result<Option<Outcome>, sqlx::Error> {
    match writing.sealed_by {
        Some(key) if !still_current(change, key).await? => Ok(Some(Outcome::KeyMismatch)),
        _ => Ok(None),
    }
}

/// A native provider is never left without a key.
fn key_needed(writing: &Writing<'_>, sealed: Option<&[u8]>) -> Option<Outcome> {
    (writing.kind.native() && sealed.is_none()).then_some(Outcome::KeyNeeded)
}

/// Removes the provider `id` if `profile` may use it; answers what it was, or none when it was not
/// connected.
pub async fn remove(
    mut change: sqlx::PgTransaction<'_>,
    profile: Uuid,
    id: Uuid,
) -> Result<Option<Saved>, sqlx::Error> {
    let removed = sqlx::query_as(concat!(
        "delete from ai_providers where id = $1 and kind = any($2) ",
        "and (owner_id = $3 or owner_id is null) returning ",
        columns!()
    ))
    .bind(id)
    .bind(Kind::KNOWN)
    .bind(profile)
    .fetch_optional(&mut *change)
    .await?;
    change.commit().await?;
    Ok(removed)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn saved(address: &str, key: Option<&[u8]>) -> Saved {
        Saved {
            id: Uuid::nil(),
            owner: Some(Uuid::nil()),
            kind: Kind::OpenaiCompatible,
            address: Some(address.to_string()),
            confirmed_host: None,
            sealed_key: key.map(<[u8]>::to_vec),
            updated_at: Utc::now(),
        }
    }

    fn writing(address: &str) -> Writing<'_> {
        Writing {
            owner: None,
            kind: Kind::OpenaiCompatible,
            address: Some(address),
            confirmed_host: None,
            sealed_key: None,
            sealed_by: None,
            keeps_key: false,
        }
    }

    #[test]
    fn only_a_confirmed_local_service_with_no_key_is_the_workshops() {
        let compatible = Kind::OpenaiCompatible;
        assert!(for_workshop(compatible, Some("ollama:11434"), false));
        assert!(!for_workshop(compatible, Some("ollama:11434"), true));
        assert!(!for_workshop(compatible, None, false));
        assert!(!for_workshop(Kind::Anthropic, Some("ollama:11434"), false));
    }

    #[test]
    fn a_new_address_drops_the_key() {
        let current = saved("https://a.example/v1", Some(b"sealed"));
        let kept = kept_key(current.clone(), &writing("https://a.example/v1"));
        assert_eq!(kept.as_deref(), Some(b"sealed".as_slice()));
        assert_eq!(kept_key(current, &writing("https://b.example/v1")), None);
    }
}
