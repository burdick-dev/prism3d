//! A profile's Discover preferences and provider connections.

use sea_query::{
    BinOper, Expr, ExprTrait, Func, Keyword, LockType, OnConflict, PostgresQueryBuilder, Query,
};
use sea_query_sqlx::SqlxBinder;
use sqlx::types::Json;
use sqlx::{AssertSqlSafe, PgPool};
use uuid::Uuid;

use super::communities::Entry;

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

#[derive(sqlx::FromRow)]
pub struct SearxngSelection {
    pub engines: Vec<String>,
    pub revision: Uuid,
}

pub async fn searxng_selection(
    pool: &PgPool,
    profile: Uuid,
) -> Result<Option<SearxngSelection>, sqlx::Error> {
    let (sql, args) = Query::select()
        .columns(["engines", "revision"])
        .from(SEARXNG)
        .and_where(Expr::col("profile_id").eq(profile))
        .build_sqlx(PostgresQueryBuilder);
    sqlx::query_as_with(AssertSqlSafe(sql), args)
        .fetch_optional(pool)
        .await
}

/// Keep the revision for an identical set, including concurrent saves of that set.
pub async fn save_searxng_selection(
    pool: &PgPool,
    profile: Uuid,
    engines: &[String],
) -> Result<(), sqlx::Error> {
    let (sql, args) = Query::insert()
        .into_table(SEARXNG)
        .columns(["profile_id", "engines", "revision"])
        .values([
            Expr::val(profile),
            Expr::val(engines.to_vec()),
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
        .build_sqlx(PostgresQueryBuilder);
    sqlx::query_with(AssertSqlSafe(sql), args)
        .execute(pool)
        .await?;
    Ok(())
}

#[derive(Default, sqlx::FromRow)]
pub struct Preferences {
    pub communities: Json<Vec<Entry>>,
    pub default_provider: Option<String>,
}

pub async fn preferences(pool: &PgPool, profile: Uuid) -> Result<Preferences, sqlx::Error> {
    let (sql, args) = Query::select()
        .columns(["communities", "default_provider"])
        .from(SETTINGS)
        .and_where(Expr::col("profile_id").eq(profile))
        .build_sqlx(PostgresQueryBuilder);
    sqlx::query_as_with(AssertSqlSafe(sql), args)
        .fetch_optional(pool)
        .await
        .map(Option::unwrap_or_default)
}

pub async fn communities(pool: &PgPool, profile: Uuid) -> Result<Vec<Entry>, sqlx::Error> {
    Ok(preferences(pool, profile).await?.communities.0)
}

pub async fn set_default_provider(
    pool: &PgPool,
    profile: Uuid,
    provider: Option<&str>,
) -> Result<(), sqlx::Error> {
    let (sql, args) = Query::insert()
        .into_table(SETTINGS)
        .columns(["profile_id", "default_provider"])
        .values([Expr::val(profile), Expr::val(provider)])
        .expect("the profile and provider fill both insert columns")
        .on_conflict(
            OnConflict::column("profile_id")
                .update_column("default_provider")
                .to_owned(),
        )
        .build_sqlx(PostgresQueryBuilder);
    sqlx::query_with(AssertSqlSafe(sql), args)
        .execute(pool)
        .await?;
    Ok(())
}

pub async fn connections(pool: &PgPool, profile: Uuid) -> Result<Vec<Connection>, sqlx::Error> {
    let (sql, args) = Query::select()
        .columns([
            "provider",
            "provider_revision",
            "credential",
            "connection_error",
        ])
        .expr_as(
            Expr::cust("floor(extract(epoch from checked_at))::bigint"),
            "checked_at",
        )
        .from(CREDENTIALS)
        .and_where(Expr::col("profile_id").eq(profile))
        .build_sqlx(PostgresQueryBuilder);
    sqlx::query_as_with(AssertSqlSafe(sql), args)
        .fetch_all(pool)
        .await
}

pub enum KeyUse {
    Search,
    Test,
}

pub async fn read_for_check(
    pool: &PgPool,
    profile: Uuid,
    provider: &str,
    purpose: KeyUse,
) -> Result<Option<Observation>, sqlx::Error> {
    // A person explicitly testing a saved key can recheck a previous refusal.
    let not_refused =
        Expr::col("connection_error").binary(BinOper::Custom("IS DISTINCT FROM"), KEY_REFUSED);
    let (sql, args) = Query::select()
        .columns(["credential", "provider_revision"])
        .expr_as(Expr::cust("nextval('discover_check_attempt')"), "attempt")
        .from(CREDENTIALS)
        .and_where(Expr::col("profile_id").eq(profile))
        .and_where(Expr::col("provider").eq(provider))
        .and_where(Expr::col("credential").is_not_null())
        .and_where_option((!matches!(purpose, KeyUse::Test)).then_some(not_refused))
        .build_sqlx(PostgresQueryBuilder);
    sqlx::query_as_with(AssertSqlSafe(sql), args)
        .fetch_optional(pool)
        .await
}

pub async fn provider_revision(
    pool: &PgPool,
    profile: Uuid,
    provider: &str,
) -> Result<i64, sqlx::Error> {
    let (sql, args) = Query::select()
        .column("provider_revision")
        .from(CREDENTIALS)
        .and_where(Expr::col("profile_id").eq(profile))
        .and_where(Expr::col("provider").eq(provider))
        .build_sqlx(PostgresQueryBuilder);
    sqlx::query_scalar_with(AssertSqlSafe(sql), args)
        .fetch_optional(pool)
        .await
        .map(Option::unwrap_or_default)
}

/// Keep a revision even on removal so an in-flight verification cannot resurrect the key.
pub async fn replace_provider(
    pool: &PgPool,
    profile: Uuid,
    provider: &str,
    revision: i64,
    credential: Option<Vec<u8>>,
) -> Result<bool, sqlx::Error> {
    let mut tx = pool.begin().await?;
    if revision == 0 {
        let (sql, args) = Query::insert()
            .into_table(CREDENTIALS)
            .columns(["profile_id", "provider"])
            .values([Expr::val(profile), Expr::val(provider)])
            .expect("the profile and provider fill both insert columns")
            .on_conflict(OnConflict::new().do_nothing().to_owned())
            .build_sqlx(PostgresQueryBuilder);
        sqlx::query_with(AssertSqlSafe(sql), args)
            .execute(&mut *tx)
            .await?;
    }
    let checked_at = if credential.is_some() {
        Func::cust("clock_timestamp").into()
    } else {
        Expr::from(Keyword::Null)
    };
    let (sql, args) = Query::update()
        .table(CREDENTIALS)
        .value("credential", credential)
        .value("provider_revision", Expr::col("provider_revision").add(1))
        .value("checked_at", checked_at)
        .value("last_check_attempt", Keyword::Null)
        .value("connection_error", Keyword::Null)
        .and_where(Expr::col("profile_id").eq(profile))
        .and_where(Expr::col("provider").eq(provider))
        .and_where(Expr::col("provider_revision").eq(revision))
        .build_sqlx(PostgresQueryBuilder);
    let result = sqlx::query_with(AssertSqlSafe(sql), args)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(result.rows_affected() == 1)
}

/// Ignore an older result if a newer check completed or the credential changed.
pub async fn record_check(
    pool: &PgPool,
    profile: Uuid,
    provider: &str,
    saved: &Observation,
    reason: Option<&'static str>,
) -> Result<bool, sqlx::Error> {
    let (sql, args) = Query::update()
        .table(CREDENTIALS)
        .value("last_check_attempt", saved.attempt)
        .value("checked_at", Func::cust("clock_timestamp"))
        .value("connection_error", reason)
        .and_where(Expr::col("profile_id").eq(profile))
        .and_where(Expr::col("provider").eq(provider))
        .and_where(Expr::col("provider_revision").eq(saved.provider_revision))
        .and_where(
            Expr::col("last_check_attempt")
                .is_null()
                .or(Expr::col("last_check_attempt").lt(saved.attempt)),
        )
        .build_sqlx(PostgresQueryBuilder);
    let result = sqlx::query_with(AssertSqlSafe(sql), args)
        .execute(pool)
        .await?;
    Ok(result.rows_affected() == 1)
}

/// Transform the latest list while holding its row lock. Provider edits never write the list.
pub async fn edit_communities(
    pool: &PgPool,
    profile: Uuid,
    edit: impl FnOnce(&mut Vec<Entry>) -> bool,
) -> Result<bool, sqlx::Error> {
    let mut tx = pool.begin().await?;
    let (sql, args) = Query::insert()
        .into_table(SETTINGS)
        .columns(["profile_id"])
        .values([Expr::val(profile)])
        .expect("the profile fills the only insert column")
        .on_conflict(OnConflict::new().do_nothing().to_owned())
        .build_sqlx(PostgresQueryBuilder);
    sqlx::query_with(AssertSqlSafe(sql), args)
        .execute(&mut *tx)
        .await?;
    let (sql, args) = Query::select()
        .column("communities")
        .from(SETTINGS)
        .and_where(Expr::col("profile_id").eq(profile))
        .lock(LockType::Update)
        .build_sqlx(PostgresQueryBuilder);
    let Json(mut communities): Json<Vec<Entry>> = sqlx::query_scalar_with(AssertSqlSafe(sql), args)
        .fetch_one(&mut *tx)
        .await?;
    if !edit(&mut communities) {
        tx.rollback().await?;
        return Ok(false);
    }
    let communities =
        serde_json::to_value(communities).map_err(|error| sqlx::Error::Encode(Box::new(error)))?;
    let (sql, args) = Query::update()
        .table(SETTINGS)
        .value("communities", communities)
        .and_where(Expr::col("profile_id").eq(profile))
        .build_sqlx(PostgresQueryBuilder);
    sqlx::query_with(AssertSqlSafe(sql), args)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(true)
}
