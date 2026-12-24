//! A profile's Discover preferences and provider connections.
mod expressions;

use sea_query::{BinOper, Expr, ExprTrait, Keyword, LockType, OnConflict, Query};
use sqlx::types::Json;
use uuid::Uuid;

use super::communities::Entry;
use crate::database::expressions::{clock, epoch_seconds};
use crate::database::{Engine, Pool, query_pool, query_tx};

const SETTINGS: &str = "discover_settings";
const CREDENTIALS: &str = "discover_credentials";
const SEARXNG: &str = "discover_searxng";

pub const KEY_REFUSED: &str = "The provider rejected the saved API key.";

#[derive(sqlx::FromRow)]
pub struct Connection {
    pub provider: String,
    pub provider_revision: i64,
    pub credential: Option<Vec<u8>>,
    pub checked_at: Option<i64>,
    pub connection_error: Option<String>,
}

impl Connection {
    pub fn key_refused(&self) -> bool {
        self.connection_error.as_deref() == Some(KEY_REFUSED)
    }
}

/// Only a read for an actual request allocates an attempt number.
#[derive(sqlx::FromRow)]
pub struct Observation {
    pub credential: Vec<u8>,
    provider_revision: i64,
    attempt: i64,
}

pub struct SearxngSelection {
    pub engines: Vec<String>,
    pub revision: Uuid,
}

pub async fn searxng_selection(
    pool: &Pool,
    profile: Uuid,
) -> Result<Option<SearxngSelection>, sqlx::Error> {
    let statement = Query::select()
        .expr(expressions::searxng_engines_json(pool.engine()))
        .column("revision")
        .from(SEARXNG)
        .and_where(Expr::col("profile_id").eq(profile))
        .take();
    let saved: Option<(Json<Vec<String>>, Uuid)> =
        query_pool!(pool, statement, query_as_with, fetch_optional)?;
    Ok(saved.map(|(Json(engines), revision)| SearxngSelection { engines, revision }))
}

/// Keep the revision for an identical set, including concurrent saves of that set.
pub async fn save_searxng_selection(
    pool: &Pool,
    profile: Uuid,
    engines: &[String],
) -> Result<(), sqlx::Error> {
    let statement = Query::insert()
        .into_table(SEARXNG)
        .columns(["profile_id", "engines", "revision"])
        .values([
            Expr::val(profile),
            expressions::searxng_engines_value(pool.engine(), engines)?,
            Expr::val(Uuid::new_v4()),
        ])
        .expect("the profile, engines and revision fill all insert columns")
        .on_conflict(
            OnConflict::column("profile_id")
                .update_columns(["engines", "revision"])
                .action_and_where(Expr::col((SEARXNG, "engines")).binary(
                    BinOper::Custom("IS DISTINCT FROM"),
                    Expr::col(("excluded", "engines")),
                ))
                .to_owned(),
        )
        .take();
    query_pool!(pool, statement, query_with, execute)?;
    Ok(())
}

#[derive(Default, sqlx::FromRow)]
pub struct Preferences {
    pub communities: Json<Vec<Entry>>,
    pub default_provider: Option<String>,
}

pub async fn preferences(pool: &Pool, profile: Uuid) -> Result<Preferences, sqlx::Error> {
    let statement = Query::select()
        .columns(["communities", "default_provider"])
        .from(SETTINGS)
        .and_where(Expr::col("profile_id").eq(profile))
        .take();
    query_pool!(pool, statement, query_as_with, fetch_optional).map(Option::unwrap_or_default)
}

pub async fn communities(pool: &Pool, profile: Uuid) -> Result<Vec<Entry>, sqlx::Error> {
    Ok(preferences(pool, profile).await?.communities.0)
}

pub async fn set_default_provider(
    pool: &Pool,
    profile: Uuid,
    provider: Option<&str>,
) -> Result<(), sqlx::Error> {
    let statement = Query::insert()
        .into_table(SETTINGS)
        .columns(["profile_id", "default_provider"])
        .values([Expr::val(profile), Expr::val(provider)])
        .expect("the profile and provider fill both insert columns")
        .on_conflict(
            OnConflict::column("profile_id")
                .update_column("default_provider")
                .to_owned(),
        )
        .take();
    query_pool!(pool, statement, query_with, execute)?;
    Ok(())
}

pub async fn connections(pool: &Pool, profile: Uuid) -> Result<Vec<Connection>, sqlx::Error> {
    let statement = Query::select()
        .columns([
            "provider",
            "provider_revision",
            "credential",
            "connection_error",
        ])
        .expr_as(
            epoch_seconds(pool.engine(), Expr::col("checked_at")),
            "checked_at",
        )
        .from(CREDENTIALS)
        .and_where(Expr::col("profile_id").eq(profile))
        .take();
    query_pool!(pool, statement, query_as_with, fetch_all)
}

pub enum KeyUse {
    Search,
    Test,
}

pub async fn read_for_check(
    pool: &Pool,
    profile: Uuid,
    provider: &str,
    purpose: KeyUse,
) -> Result<Option<Observation>, sqlx::Error> {
    // A person explicitly testing a saved key can recheck a previous refusal.
    let not_refused =
        Expr::col("connection_error").binary(BinOper::Custom("IS DISTINCT FROM"), KEY_REFUSED);
    let mut statement = Query::select()
        .columns(["credential", "provider_revision"])
        .from(CREDENTIALS)
        .and_where(Expr::col("profile_id").eq(profile))
        .and_where(Expr::col("provider").eq(provider))
        .and_where(Expr::col("credential").is_not_null())
        .and_where_option((!matches!(purpose, KeyUse::Test)).then_some(not_refused))
        .take();
    match pool.engine() {
        Engine::Postgres => {
            statement.expr_as(expressions::postgres_check_attempt(), "attempt");
            query_pool!(pool, statement, query_as_with, fetch_optional)
        }
        Engine::Sqlite => {
            // Read the eligible key and reserve its attempt under the same write
            // transaction. No attempt is allocated without a key, and neither
            // the transaction nor its writer reservation spans the provider call.
            let mut tx = pool.begin().await?;
            let saved: Option<(Vec<u8>, i64)> =
                query_tx!(&mut tx, statement, query_as_with, fetch_optional)?;
            let observed = if let Some((credential, provider_revision)) = saved {
                let next = Query::update()
                    .table("discover_check_attempt")
                    .value("value", Expr::col("value").add(1))
                    .returning_col("value")
                    .take();
                let attempt = query_tx!(&mut tx, next, query_scalar_with, fetch_one)?;
                Some(Observation {
                    credential,
                    provider_revision,
                    attempt,
                })
            } else {
                None
            };
            tx.commit().await?;
            Ok(observed)
        }
    }
}

pub async fn provider_revision(
    pool: &Pool,
    profile: Uuid,
    provider: &str,
) -> Result<i64, sqlx::Error> {
    let statement = Query::select()
        .column("provider_revision")
        .from(CREDENTIALS)
        .and_where(Expr::col("profile_id").eq(profile))
        .and_where(Expr::col("provider").eq(provider))
        .take();
    query_pool!(pool, statement, query_scalar_with, fetch_optional).map(Option::unwrap_or_default)
}

/// Keep a revision even on removal so an in-flight verification cannot resurrect the key.
pub async fn replace_provider(
    pool: &Pool,
    profile: Uuid,
    provider: &str,
    revision: i64,
    credential: Option<Vec<u8>>,
) -> Result<bool, sqlx::Error> {
    let mut tx = pool.begin().await?;
    if revision == 0 {
        let statement = Query::insert()
            .into_table(CREDENTIALS)
            .columns(["profile_id", "provider"])
            .values([Expr::val(profile), Expr::val(provider)])
            .expect("the profile and provider fill both insert columns")
            .on_conflict(OnConflict::new().do_nothing().to_owned())
            .take();
        query_tx!(&mut tx, statement, query_with, execute)?;
    }
    let checked_at = if credential.is_some() {
        clock(tx.engine())
    } else {
        Expr::from(Keyword::Null)
    };
    let statement = Query::update()
        .table(CREDENTIALS)
        .value("credential", credential)
        .value("provider_revision", Expr::col("provider_revision").add(1))
        .value("checked_at", checked_at)
        .value("last_check_attempt", Keyword::Null)
        .value("connection_error", Keyword::Null)
        .and_where(Expr::col("profile_id").eq(profile))
        .and_where(Expr::col("provider").eq(provider))
        .and_where(Expr::col("provider_revision").eq(revision))
        .take();
    let result = query_tx!(&mut tx, statement, query_with, execute)?;
    tx.commit().await?;
    Ok(result.rows_affected() == 1)
}

/// Ignore an older result if a newer check completed or the credential changed.
pub async fn record_check(
    pool: &Pool,
    profile: Uuid,
    provider: &str,
    saved: &Observation,
    reason: Option<&'static str>,
) -> Result<bool, sqlx::Error> {
    let statement = Query::update()
        .table(CREDENTIALS)
        .value("last_check_attempt", saved.attempt)
        .value("checked_at", clock(pool.engine()))
        .value("connection_error", reason)
        .and_where(Expr::col("profile_id").eq(profile))
        .and_where(Expr::col("provider").eq(provider))
        .and_where(Expr::col("provider_revision").eq(saved.provider_revision))
        .and_where(
            Expr::col("last_check_attempt")
                .is_null()
                .or(Expr::col("last_check_attempt").lt(saved.attempt)),
        )
        .take();
    let result = query_pool!(pool, statement, query_with, execute)?;
    Ok(result.rows_affected() == 1)
}

/// Transform the latest list while holding its row lock. Provider edits never write the list.
pub async fn edit_communities(
    pool: &Pool,
    profile: Uuid,
    edit: impl FnOnce(&mut Vec<Entry>) -> bool,
) -> Result<bool, sqlx::Error> {
    let mut tx = pool.begin().await?;
    let insert = Query::insert()
        .into_table(SETTINGS)
        .columns(["profile_id"])
        .values([Expr::val(profile)])
        .expect("the profile fills the only insert column")
        .on_conflict(OnConflict::new().do_nothing().to_owned())
        .take();
    query_tx!(&mut tx, insert, query_with, execute)?;
    let read = Query::select()
        .column("communities")
        .from(SETTINGS)
        .and_where(Expr::col("profile_id").eq(profile))
        .lock(LockType::Update)
        .take();
    let Json(mut communities): Json<Vec<Entry>> =
        query_tx!(&mut tx, read, query_scalar_with, fetch_one)?;
    if !edit(&mut communities) {
        tx.rollback().await?;
        return Ok(false);
    }
    let communities =
        serde_json::to_value(communities).map_err(|error| sqlx::Error::Encode(Box::new(error)))?;
    let update = Query::update()
        .table(SETTINGS)
        .value("communities", communities)
        .and_where(Expr::col("profile_id").eq(profile))
        .take();
    query_tx!(&mut tx, update, query_with, execute)?;
    tx.commit().await?;
    Ok(true)
}
