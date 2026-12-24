//! Personal connections. Every read, write and sealed credential is scoped
//! to the session profile. No database lock spans a request to Prusa.

use printer_service::database::{Engine, Pool, Transaction, now};
use printer_service::{query_pool, query_tx};
use sea_query::{Expr, ExprTrait, Func, Order, Query};
use serde::{Deserialize, Serialize};
use sqlx::types::chrono::{DateTime, Utc};
use uuid::Uuid;

use super::{Failure, Grant, Registration, Tokens};
use crate::SettingsKey;
use crate::error::{ApiError, ApiResult, internal};
use crate::machines_key_check as key_check;

mod camera;
pub(super) mod clients;
mod consent;
mod dialect;
mod edit;
pub(super) mod fleet;
mod local;
pub(super) use camera::PhotoTarget;
pub(super) use consent::{Destination, cancel, require_target};
pub(super) use edit::Edit;

pub(super) const STALE: ApiError = ApiError::Conflict("Prusa connection changed. Check again.");
pub(super) const NO_KEY: ApiError = ApiError::Unavailable("Restore the workshop settings key.");

const ACCOUNTS: &str = "prusa_accounts";
const BINDINGS: &str = "prusa_printers";
const SIGN_INS: &str = "prusa_sign_ins";
const POLL_DUE: &str = "prusa_poll_due";
const LOCAL_MATCHES: &str = "prusa_local_matches";

fn account_binding(account: &'static str, binding: &'static str) -> Expr {
    Expr::col((account, "profile_id"))
        .equals((binding, "profile_id"))
        .and(Expr::col((account, "id")).equals((binding, "account_id")))
}

fn organization_id(column: Expr) -> Expr {
    Func::cust("nullif").args([column, Expr::val("")]).into()
}

/// Called with the settings key check locked. Do not adopt another key while
/// a grant needs the old one unless the operator explicitly requested recovery.
pub(crate) async fn approve_key_change(
    change: &mut Transaction<'_>,
    _key: &SettingsKey,
    replace: bool,
) -> Result<bool, sqlx::Error> {
    if !replace {
        let grants = Query::select()
            .column("id")
            .from(ACCOUNTS)
            .and_where(Expr::col("sealed_grant").is_not_null())
            .take();
        let statement = Query::select().expr(Expr::exists(grants)).take();
        let exists: bool = query_tx!(&mut *change, statement, query_scalar_with, fetch_one)?;
        if exists {
            return Ok(false);
        }
    }
    // Pending sign-ins are sealed with the old key too.
    for table in [SIGN_INS, ACCOUNTS] {
        let statement = Query::delete().from_table(table).take();
        query_tx!(&mut *change, statement, query_with, execute)?;
    }
    Ok(true)
}

#[derive(Deserialize, Serialize, Clone, Copy)]
#[serde(deny_unknown_fields)]
pub(super) struct Action {
    pub id: Uuid,
    pub revision: Uuid,
}

impl Action {
    fn account_scope(self, profile: Uuid) -> Expr {
        Expr::col("profile_id")
            .eq(profile)
            .and(Expr::col("id").eq(self.id))
            .and(Expr::col("revision").eq(self.revision))
    }

    fn binding_scope(self, profile: Uuid) -> Expr {
        Expr::col("profile_id")
            .eq(profile)
            .and(Expr::col("account_id").eq(self.id))
            .and(Expr::col("verified_revision").eq(self.revision))
    }
}

#[derive(sqlx::FromRow)]
pub(super) struct Saved {
    pub id: Uuid,
    pub name: String,
    pub revision: Uuid,
    pub subject_hash: Vec<u8>,
    pub sealed_grant: Option<Vec<u8>>,
    pub checked_at: DateTime<Utc>,
    #[sqlx(default)]
    pub has_printers: bool,
    // Only the lease supplies this. The database clock before any provider
    // I/O is a conservative lower bound for every detail in this check.
    #[sqlx(default)]
    check_started_at: Option<DateTime<Utc>>,
}

impl Saved {
    const COLUMNS: [&str; 6] = [
        "id",
        "name",
        "revision",
        "subject_hash",
        "sealed_grant",
        "checked_at",
    ];

    fn action(&self) -> Action {
        Action {
            id: self.id,
            revision: self.revision,
        }
    }
}

pub(super) enum Check<'a> {
    Renewed,
    Verified,
    Polled,
    Photo,
    Failed(&'a Failure),
}

pub(super) struct Accounts<'a> {
    pub profile: Uuid,
    pub pool: &'a Pool,
    pub key: &'a SettingsKey,
    pub app: &'a Registration,
}

pub(super) async fn list(pool: &Pool, profile: Uuid) -> ApiResult<Vec<Saved>> {
    let printers = Query::select()
        .column("id")
        .from(BINDINGS)
        .and_where(account_binding(ACCOUNTS, BINDINGS))
        .and_where(Expr::col("verified_revision").equals((ACCOUNTS, "revision")))
        .take();
    let statement = Query::select()
        .columns(Saved::COLUMNS)
        .expr_as(Expr::exists(printers), "has_printers")
        .from(ACCOUNTS)
        .and_where(Expr::col("profile_id").eq(profile))
        .order_by_expr(Func::lower(Expr::col("name")).into(), Order::Asc)
        .take();
    query_pool!(pool, statement, query_as_with, fetch_all).map_err(internal("list Prusa accounts"))
}

fn current(count: u64) -> ApiResult<()> {
    if count == 1 { Ok(()) } else { Err(STALE) }
}

impl Accounts<'_> {
    pub(super) async fn write(&self) -> ApiResult<Transaction<'_>> {
        let mut tx = self
            .pool
            .begin()
            .await
            .map_err(internal("start Prusa save"))?;
        if !key_check::still_current(&mut tx, self.key)
            .await
            .map_err(internal("check settings key"))?
        {
            return Err(NO_KEY);
        }
        Ok(tx)
    }

    fn context(&self, purpose: &str, binding: &[u8]) -> Vec<u8> {
        let mut context = format!(
            "prism3d.prusa.profile.v1\0{purpose}\0{}\0{}\0{}\0{}\0",
            self.profile,
            self.app.transport.issuer(),
            self.app.client_id,
            self.app.redirect_uri,
        )
        .into_bytes();
        context.extend_from_slice(binding);
        context
    }

    fn grant_context(&self, id: Uuid, revision: Uuid, subject: &[u8]) -> Vec<u8> {
        let mut context = self.context("grant", id.as_bytes());
        context.extend_from_slice(revision.as_bytes());
        context.extend_from_slice(subject);
        context
    }

    fn seal(&self, context: &[u8], value: impl Serialize) -> ApiResult<Vec<u8>> {
        let bytes = serde_json::to_vec(&value).map_err(internal("encode Prusa credential"))?;
        self.key
            .seal_bytes(context, &bytes)
            .ok_or_else(|| ApiError::internal("seal Prusa credential", "encryption failed"))
    }

    pub fn open(&self, saved: &Saved) -> Option<Grant> {
        let context = self.grant_context(saved.id, saved.revision, &saved.subject_hash);
        let bytes = self
            .key
            .open_bytes(&context, saved.sealed_grant.as_deref()?)?;
        Some(Grant {
            registration: self.app.clone(),
            profile: self.profile,
            tokens: serde_json::from_slice(&bytes).ok()?,
        })
    }

    pub fn connected(&self, row: &Saved) -> bool {
        self.open(row).is_some_and(|g| {
            g.tokens.refresh_token.is_some() || g.tokens.expires > std::time::SystemTime::now()
        })
    }

    pub async fn checkout(&self, action: Action, check: Uuid) -> ApiResult<Saved> {
        let mut tx = self
            .pool
            .begin()
            .await
            .map_err(internal("start Prusa check"))?;
        let saved = self.lease(&mut tx, action, check).await?;
        commit(tx).await?;
        Ok(saved)
    }

    async fn lease(
        &self,
        tx: &mut Transaction<'_>,
        action: Action,
        check: Uuid,
    ) -> ApiResult<Saved> {
        const LEASE_SECONDS: i32 = 90;
        let engine = tx.engine();
        let now = tx.now();
        let started = Expr::cust_with_expr(
            match engine {
                Engine::Postgres => "$1 AS check_started_at",
                Engine::Sqlite => "? AS check_started_at",
            },
            now.clone(),
        );
        let statement = Query::update()
            .table(ACCOUNTS)
            .value("check_id", check)
            .value(
                "check_until",
                dialect::after(engine, now.clone(), LEASE_SECONDS),
            )
            .and_where(action.account_scope(self.profile))
            .and_where(Expr::col("sealed_grant").is_not_null())
            .and_where(
                Expr::col("check_id")
                    .is_null()
                    .or(Expr::col("check_until").lt(now)),
            )
            .returning(
                Query::returning()
                    .exprs(Saved::COLUMNS.map(Expr::col).into_iter().chain([started])),
            )
            .take();
        query_tx!(tx, statement, query_as_with, fetch_optional)
            .map_err(internal("start Prusa check"))?
            .ok_or(STALE)
    }

    /// A long batch must stop issuing calls when consent changes, even
    /// though the final conditional write also discards stale responses.
    pub async fn active(&self, id: Uuid, check: Uuid) -> Result<(), super::Failure> {
        let lease = Query::select()
            .column("id")
            .from(ACCOUNTS)
            .and_where(Expr::col("profile_id").eq(self.profile))
            .and_where(Expr::col("id").eq(id))
            .and_where(Expr::col("check_id").eq(check))
            .and_where(Expr::col("check_until").gt(now(self.pool.engine())))
            .take();
        let statement = Query::select().expr(Expr::exists(lease)).take();
        let active: bool = query_pool!(self.pool, statement, query_scalar_with, fetch_one)
            .map_err(|error| {
                tracing::error!(%error, "check Prusa lease failed");
                super::Failure::Unavailable
            })?;
        active.then_some(()).ok_or(super::Failure::Unavailable)
    }

    /// Save rotations even when the following identity check fails. A check
    /// started before a replacement or disconnect cannot restore the old grant.
    pub async fn checked(
        &self,
        saved: &Saved,
        check: Uuid,
        tokens: Option<&Tokens>,
        outcome: Check<'_>,
    ) -> ApiResult<Transaction<'_>> {
        let context = self.grant_context(saved.id, saved.revision, &saved.subject_hash);
        let sealed = tokens.map(|t| self.seal(&context, t)).transpose()?;
        let mut tx = self.write().await?;
        let verified = matches!(outcome, Check::Verified | Check::Polled);
        let renewed = matches!(outcome, Check::Renewed);
        let needs_live_lease = matches!(outcome, Check::Polled | Check::Photo);
        let now = tx.now();
        let statement = Query::update()
            .table(ACCOUNTS)
            .value("sealed_grant", sealed)
            .value(
                "check_id",
                Expr::case(Expr::val(renewed), Expr::col("check_id")),
            )
            .value(
                "check_until",
                Expr::case(Expr::val(renewed), Expr::col("check_until")),
            )
            .value(
                "checked_at",
                Expr::case(Expr::val(verified), now.clone()).finally(Expr::col("checked_at")),
            )
            .value("verified_check", verified.then_some(check))
            .and_where(saved.action().account_scope(self.profile))
            .and_where(Expr::col("check_id").eq(check))
            .and_where_option(needs_live_lease.then(|| Expr::col("check_until").gt(now)))
            .take();
        let result = query_tx!(&mut tx, statement, query_with, execute)
            .map_err(internal("save Prusa check"))?;
        current(result.rows_affected())?;
        if let Check::Failed(failure) = outcome {
            self.back_off(&mut tx, saved.id, failure).await?;
        }
        // Keep the account locked until the corresponding snapshots are
        // committed. Another viewer must never see a free lease and old due times.
        Ok(tx)
    }
}

pub(super) async fn commit(tx: Transaction<'_>) -> ApiResult<()> {
    tx.commit().await.map_err(internal("commit Prusa check"))
}

pub(super) async fn disconnect(pool: &Pool, profile: Uuid, action: Action) -> ApiResult<()> {
    let statement = Query::delete()
        .from_table(ACCOUNTS)
        .and_where(action.account_scope(profile))
        .take();
    let result =
        query_pool!(pool, statement, query_with, execute).map_err(internal("disconnect Prusa"))?;
    current(result.rows_affected())
}
