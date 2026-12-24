//! The connected AI providers (ADR 0027). A connection belongs to the profile that made it, and only
//! that profile sees, uses or changes it; a confirmed local service with no key belongs to the
//! workshop, for every profile. A provider is only the connection: each profile chooses, for each
//! feature, a model from those its providers list.

use chrono::{DateTime, TimeDelta, Utc};
use prism3d_host_db::{Pool, Transaction, query_pool, query_tx};
use sea_query::{
    Condition, Expr, ExprTrait, Func, IntoColumnRef, LockType, OnConflict, Order, Query,
    SelectStatement,
};
use uuid::Uuid;

use super::key_check::still_current_host;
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

pub(super) const PROVIDERS: &str = "ai_providers";
pub(super) const SAVED_COLUMNS: [&str; 7] = [
    "id",
    "owner_id",
    "kind",
    "address",
    "confirmed_host",
    "sealed_key",
    "updated_at",
];

pub(super) fn known_kind(column: impl IntoColumnRef) -> Expr {
    Expr::col(column).is_in(Kind::KNOWN)
}

/// A provider this version can use, owned by `profile` or shared with the workshop.
pub(super) fn usable_by(profile: Uuid) -> Condition {
    Condition::all().add(known_kind("kind")).add(
        Expr::col("owner_id")
            .eq(profile)
            .or(Expr::col("owner_id").is_null()),
    )
}

fn visible_providers(profile: Uuid) -> SelectStatement {
    Query::select()
        .columns(SAVED_COLUMNS)
        .from(PROVIDERS)
        .cond_where(usable_by(profile))
        .take()
}

/// The providers `profile` may use, its own and the workshop's, in the order they were added.
pub async fn list(pool: &Pool, profile: Uuid) -> Result<Vec<Saved>, sqlx::Error> {
    let statement = visible_providers(profile)
        .order_by("created_at", Order::Asc)
        .order_by("id", Order::Asc)
        .take();
    query_pool!(pool, statement, query_as_with, fetch_all)
}

/// The provider `id`, if it is connected and `profile` may use it.
pub async fn one(pool: &Pool, profile: Uuid, id: Uuid) -> Result<Option<Saved>, sqlx::Error> {
    let statement = visible_providers(profile)
        .and_where(Expr::col("id").eq(id))
        .take();
    query_pool!(pool, statement, query_as_with, fetch_optional)
}

/// Connects a new provider as `id`, the id its key was sealed for.
pub async fn add(
    change: &mut Transaction<'_>,
    id: Uuid,
    writing: &Writing<'_>,
) -> Result<Outcome, sqlx::Error> {
    if let Some(refused) = key_needed(writing, writing.sealed_key) {
        return Ok(refused);
    }
    if let Some(refused) = refusal(change, writing).await? {
        return Ok(refused);
    }
    let statement = Query::insert()
        .into_table(PROVIDERS)
        .columns([
            "id",
            "owner_id",
            "kind",
            "address",
            "confirmed_host",
            "sealed_key",
            "created_at",
            "updated_at",
        ])
        .values_panic([
            id.into(),
            writing.owner.into(),
            writing.kind.stored_name().into(),
            writing.address.into(),
            writing.confirmed_host.into(),
            writing.sealed_key.map(<[u8]>::to_vec).into(),
            change.now(),
            change.now(),
        ])
        .on_conflict(OnConflict::new().do_nothing().to_owned())
        .returning(Query::returning().columns(SAVED_COLUMNS))
        .take();
    let added: Option<Saved> = query_tx!(change, statement, query_as_with, fetch_optional)?;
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
    change: &mut Transaction<'_>,
    profile: Uuid,
    id: Uuid,
    revision: DateTime<Utc>,
    writing: &Writing<'_>,
) -> Result<Outcome, sqlx::Error> {
    if let Some(refused) = refusal(change, writing).await? {
        return Ok(refused);
    }
    // SQLite reserves the writer before this read; PostgreSQL locks the provider row.
    let statement = visible_providers(profile)
        .and_where(Expr::col("id").eq(id))
        .lock(LockType::Update)
        .take();
    let current: Option<Saved> = query_tx!(&mut *change, statement, query_as_with, fetch_optional)?;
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
    let outcome = update(change, id, revision, writing, sealed).await?;
    if address_moves && matches!(outcome, Outcome::Saved(_)) {
        // Another address is another server: the models chosen on this one go.
        super::choices::store::forget(change, id).await?;
    }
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
    change: &mut Transaction<'_>,
    id: Uuid,
    revision: DateTime<Utc>,
    writing: &Writing<'_>,
    sealed: Option<Vec<u8>>,
) -> Result<Outcome, sqlx::Error> {
    let updated_at = next_revision(change, revision)
        .ok_or_else(|| sqlx::Error::Protocol("AI provider revision is out of range".into()))?;
    let statement = Query::update()
        .table(PROVIDERS)
        .value("address", writing.address)
        .value("confirmed_host", writing.confirmed_host)
        .value("sealed_key", sealed)
        .value("updated_at", updated_at)
        .and_where(Expr::col("id").eq(id))
        .returning(Query::returning().columns(SAVED_COLUMNS))
        .take();
    written(query_tx!(change, statement, query_as_with, fetch_one))
}

/// A successful edit must invalidate the submitted revision, even if database time has not
/// advanced (or the transaction began before a competing write). Both stores keep microseconds.
pub(super) fn next_revision(change: &Transaction<'_>, previous: DateTime<Utc>) -> Option<Expr> {
    let minimum = previous.checked_add_signed(TimeDelta::microseconds(1))?;
    Some(Func::greatest([change.now(), Expr::val(minimum)]).into())
}

/// Why a save that would keep `sealed` is refused, if it is.
/// A save that seals a key first holds the settings key's check value, before any provider row,
/// in the order the start-up check takes them, so the two never wait on each other.
pub(super) async fn refusal(
    change: &mut Transaction<'_>,
    writing: &Writing<'_>,
) -> Result<Option<Outcome>, sqlx::Error> {
    match writing.sealed_by {
        Some(key) if !still_current_host(change, key).await? => Ok(Some(Outcome::KeyMismatch)),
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
    change: &mut Transaction<'_>,
    profile: Uuid,
    id: Uuid,
) -> Result<Option<Saved>, sqlx::Error> {
    let statement = Query::delete()
        .from_table(PROVIDERS)
        .and_where(Expr::col("id").eq(id))
        .cond_where(usable_by(profile))
        .returning(Query::returning().columns(SAVED_COLUMNS))
        .take();
    query_tx!(change, statement, query_as_with, fetch_optional)
}

#[cfg(test)]
mod tests;
