//! Keeping ChatGPT sign-ins: those started and not yet finished, this server's host and client ids,
//! and the saved sign-in, refreshed one request at a time.

use sea_query::{
    Condition, Expr, ExprTrait, Func, LockType, OnConflict, PostgresQueryBuilder, Query,
};
use sea_query_sqlx::SqlxBinder;
use sqlx::types::chrono::DateTime;
use sqlx::types::chrono::Utc;
use sqlx::{AssertSqlSafe, PgConnection, PgPool};
use uuid::Uuid;

use super::sign_in::Host;
use super::sign_in::Pending;
use super::sign_in::Replacing;
use crate::ai::provider::Kind;
use crate::ai::store::Outcome;
use crate::ai::store::Saved;
use crate::ai::store::Writing;
use crate::ai::store::{PROVIDERS, SAVED_COLUMNS, refusal};

const HOST: &str = "ai_chatgpt_host";
const SIGN_INS: &str = "ai_chatgpt_sign_ins";

/// How long a started sign-in may wait to be finished.
const MINUTES_TO_FINISH: i32 = 10;

/// This server's host id, made at its first sign-in, and the client id OpenAI issued it, if any.
pub async fn host(pool: &PgPool) -> Result<Host, sqlx::Error> {
    let (sql, args) = Query::insert()
        .into_table(HOST)
        .columns(["host_id"])
        .values_panic([Uuid::new_v4().into()])
        .on_conflict(OnConflict::new().do_nothing().to_owned())
        .build_sqlx(PostgresQueryBuilder);
    sqlx::query_with(AssertSqlSafe(sql), args)
        .execute(pool)
        .await?;
    let (sql, args) = Query::select()
        .columns(["host_id", "client_id"])
        .from(HOST)
        .build_sqlx(PostgresQueryBuilder);
    let (host_id, client_id) = sqlx::query_as_with(AssertSqlSafe(sql), args)
        .fetch_one(pool)
        .await?;
    Ok(Host { host_id, client_id })
}

/// Starts a sign-in for `profile`; those left unfinished past their time are forgotten.
pub async fn begin(pool: &PgPool, profile: Uuid, pending: &Pending) -> Result<(), sqlx::Error> {
    let (sql, args) = Query::delete()
        .from_table(SIGN_INS)
        .and_where(Expr::col("expires_at").lte(Expr::current_timestamp()))
        .build_sqlx(PostgresQueryBuilder);
    sqlx::query_with(AssertSqlSafe(sql), args)
        .execute(pool)
        .await?;
    // Expiry and its checks use the database clock, including across processes.
    let expires_at = Expr::current_timestamp().add(Expr::cust_with_expr(
        "make_interval(mins => $1)",
        MINUTES_TO_FINISH,
    ));
    let (sql, args) = Query::insert()
        .into_table(SIGN_INS)
        .columns([
            "state",
            "verifier",
            "nonce",
            "client_id",
            "replaces",
            "revision",
            "expires_at",
            "profile_id",
        ])
        .values_panic([
            pending.state.as_str().into(),
            pending.verifier.as_str().into(),
            pending.nonce.as_str().into(),
            pending.client_id.as_deref().into(),
            pending.replaces.map(|replacing| replacing.id).into(),
            pending.replaces.map(|replacing| replacing.revision).into(),
            expires_at,
            profile.into(),
        ])
        .build_sqlx(PostgresQueryBuilder);
    sqlx::query_with(AssertSqlSafe(sql), args)
        .execute(pool)
        .await
        .map(drop)
}

#[derive(sqlx::FromRow)]
struct Started {
    state: String,
    verifier: String,
    nonce: String,
    client_id: Option<String>,
    replaces: Option<Uuid>,
    revision: Option<DateTime<Utc>>,
}

impl From<Started> for Pending {
    fn from(started: Started) -> Self {
        let replaces = started.replaces.zip(started.revision);
        Self {
            state: started.state,
            verifier: started.verifier,
            nonce: started.nonce,
            client_id: started.client_id,
            replaces: replaces.map(|(id, revision)| Replacing { id, revision }),
        }
    }
}

fn pending_for(profile: Uuid, state: &str) -> Condition {
    Condition::all()
        .add(Expr::col("state").eq(state))
        .add(Expr::col("profile_id").eq(profile))
        .add(Expr::col("expires_at").gt(Expr::current_timestamp()))
}

/// The sign-in `state` names, while `profile`, which started it, may still finish it; it stays until
/// it is taken.
pub async fn find(
    pool: &PgPool,
    profile: Uuid,
    state: &str,
) -> Result<Option<Pending>, sqlx::Error> {
    let (sql, args) = Query::select()
        .columns([
            "state",
            "verifier",
            "nonce",
            "client_id",
            "replaces",
            "revision",
        ])
        .from(SIGN_INS)
        .cond_where(pending_for(profile, state))
        .build_sqlx(PostgresQueryBuilder);
    let found: Option<Started> = sqlx::query_as_with(AssertSqlSafe(sql), args)
        .fetch_optional(pool)
        .await?;
    Ok(found.map(Pending::from))
}

/// Takes the sign-in `state` names for `profile`, so it is finished once; false once it expired or
/// was taken.
pub async fn take(pool: &PgPool, profile: Uuid, state: &str) -> Result<bool, sqlx::Error> {
    let (sql, args) = Query::delete()
        .from_table(SIGN_INS)
        .cond_where(pending_for(profile, state))
        .build_sqlx(PostgresQueryBuilder);
    let taken = sqlx::query_with(AssertSqlSafe(sql), args)
        .execute(pool)
        .await?;
    Ok(taken.rows_affected() == 1)
}

/// What finishing a sign-in saves.
pub struct Saving<'a> {
    pub id: Uuid,
    /// The profile that signed in, whose connection it is.
    pub owner: Uuid,
    /// The revision of the connection `id` it replaces; none to connect ChatGPT where none is.
    pub replaces: Option<DateTime<Utc>>,
    pub client_id: &'a str,
    pub writing: &'a Writing<'a>,
}

/// Saves a finished sign-in with the client id it was issued, together or not at all. It is
/// saved only while ChatGPT is as the person saw it when they started: not connected, or the
/// connection they replace, unchanged.
pub async fn save(change: &mut PgConnection, saving: &Saving<'_>) -> Result<Outcome, sqlx::Error> {
    if let Some(refused) = refusal(change, saving.writing).await? {
        return Ok(refused);
    }
    let saved = written(change, saving).await?;
    let kept = issued(change, saving.client_id).await?;
    match saved.filter(|_| kept) {
        Some(saved) => Ok(Outcome::Saved(saved)),
        None => Ok(Outcome::Changed),
    }
}

async fn written(
    change: &mut PgConnection,
    saving: &Saving<'_>,
) -> Result<Option<Saved>, sqlx::Error> {
    let sealed = saving.writing.sealed_key.map(<[u8]>::to_vec);
    let kind = Kind::Chatgpt.stored_name();
    let (sql, args) = match saving.replaces {
        None => Query::insert()
            .into_table(PROVIDERS)
            .columns(["id", "kind", "sealed_key", "owner_id"])
            .values_panic([
                saving.id.into(),
                kind.into(),
                sealed.into(),
                saving.owner.into(),
            ])
            .on_conflict(OnConflict::new().do_nothing().to_owned())
            .returning(Query::returning().columns(SAVED_COLUMNS))
            .build_sqlx(PostgresQueryBuilder),
        Some(revision) => Query::update()
            .table(PROVIDERS)
            .value("sealed_key", sealed)
            .value("updated_at", Expr::current_timestamp())
            .and_where(Expr::col("id").eq(saving.id))
            .and_where(Expr::col("kind").eq(kind))
            .and_where(Expr::col("owner_id").eq(saving.owner))
            .and_where(Expr::col("updated_at").eq(revision))
            .returning(Query::returning().columns(SAVED_COLUMNS))
            .build_sqlx(PostgresQueryBuilder),
    };
    sqlx::query_as_with(AssertSqlSafe(sql), args)
        .fetch_optional(change)
        .await
}

/// Keeps the client id OpenAI issued this server at its first sign-in. Answers whether
/// `client_id` is the one kept: another first sign-in that finished meanwhile keeps its own.
async fn issued(change: &mut PgConnection, client_id: &str) -> Result<bool, sqlx::Error> {
    let (sql, args) = Query::update()
        .table(HOST)
        .value(
            "client_id",
            Func::coalesce([Expr::col("client_id"), Expr::val(client_id)]),
        )
        .returning(Query::returning().column("client_id"))
        .build_sqlx(PostgresQueryBuilder);
    let kept: String = sqlx::query_scalar_with(AssertSqlSafe(sql), args)
        .fetch_one(change)
        .await?;
    Ok(kept == client_id)
}

/// The saved sign-in of the ChatGPT provider `id`, held until `change` ends so it is refreshed
/// once at a time.
pub async fn held(change: &mut PgConnection, id: Uuid) -> Result<Option<Vec<u8>>, sqlx::Error> {
    let (sql, args) = Query::select()
        .column("sealed_key")
        .from(PROVIDERS)
        .and_where(Expr::col("id").eq(id))
        .and_where(Expr::col("kind").eq(Kind::Chatgpt.stored_name()))
        .lock(LockType::Update)
        .build_sqlx(PostgresQueryBuilder);
    sqlx::query_scalar_with(AssertSqlSafe(sql), args)
        .fetch_optional(change)
        .await
}

/// Replaces the saved sign-in with a refreshed one. Its revision stays: nothing a person changed.
pub async fn refreshed(
    change: &mut PgConnection,
    id: Uuid,
    sealed: &[u8],
) -> Result<(), sqlx::Error> {
    let (sql, args) = Query::update()
        .table(PROVIDERS)
        .value("sealed_key", sealed.to_vec())
        .and_where(Expr::col("id").eq(id))
        .build_sqlx(PostgresQueryBuilder);
    sqlx::query_with(AssertSqlSafe(sql), args)
        .execute(change)
        .await
        .map(drop)
}

#[cfg(test)]
mod tests;
