//! A sign-in and the resulting grant belong to the same signed-in profile.
//! The selected connection, name and revision are sealed before leaving Prism3D.

use printer_service::database::{Pool, Read, Transaction, expressions::lock};
use printer_service::{query_pool, query_read, query_tx};
use sea_query::{Expr, ExprTrait, LockType, OnConflict, Query};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use uuid::Uuid;

use super::{
    ACCOUNTS, Accounts, Action, BINDINGS, SIGN_INS, STALE, account_binding, current, dialect,
};
use crate::error::{ApiError, ApiResult, internal};
use crate::prusa::{ATTEMPT_LIFETIME, Grant, Pending};

#[derive(Deserialize, Serialize, Clone, Copy)]
#[serde(rename_all = "snake_case")]
pub(in crate::prusa) enum Destination {
    General,
    Library,
    Printers,
}

#[derive(Deserialize, Serialize)]
struct Consent {
    verifier: String,
    destination: Destination,
    name: String,
    target: Option<Action>,
}

pub(in crate::prusa) struct Claimed {
    pub pending: Pending,
    pub destination: Destination,
    pub save: Save,
}

pub(in crate::prusa) struct Save {
    hash: [u8; 32],
    name: String,
    target: Option<Action>,
}

/// Reject foreign or stale IDs before contacting Prusa. Check again in the
/// short transaction that saves the attempt, in case registration took time.
pub(in crate::prusa) async fn require_target(
    db: Read<'_, '_>,
    profile: Uuid,
    action: Action,
) -> ApiResult<()> {
    let mut statement = Query::select()
        .column("id")
        .from(ACCOUNTS)
        .and_where(action.account_scope(profile))
        .take();
    lock(&mut statement, db.engine(), LockType::Share);
    let _matched: Uuid = query_read!(db, statement, query_scalar_with, fetch_optional)
        .map_err(internal("check Prusa replacement"))?
        .ok_or(STALE)?;
    Ok(())
}

impl Accounts<'_> {
    pub async fn begin(
        &self,
        name: String,
        target: Option<Action>,
        destination: Destination,
    ) -> ApiResult<url::Url> {
        let (url, pending) = self.app.begin(self.profile);
        let hash = Sha256::digest(pending.state.as_bytes());
        let context = self.context("attempt", &hash);
        let sealed = self.seal(
            &context,
            Consent {
                verifier: pending.verifier,
                name,
                target,
                destination,
            },
        )?;
        let mut tx = self.write().await?;
        if let Some(action) = target {
            require_target((&mut tx).into(), self.profile, action).await?;
        }
        let attempt_columns = [
            "replacing",
            "attempt_hash",
            "sealed_attempt",
            "attempt_until",
        ];
        let statement = Query::insert()
            .into_table(SIGN_INS)
            .columns(["profile_id"].into_iter().chain(attempt_columns))
            .values_panic([
                self.profile.into(),
                target.map(|t| t.id).into(),
                hash.as_slice().into(),
                sealed.into(),
                dialect::after(tx.engine(), tx.now(), ATTEMPT_LIFETIME.as_secs_f64()),
            ])
            .on_conflict(
                OnConflict::column("profile_id")
                    .update_columns(attempt_columns)
                    .to_owned(),
            )
            .take();
        query_tx!(&mut tx, statement, query_with, execute)
            .map_err(internal("start Prusa sign-in"))?;
        tx.commit()
            .await
            .map_err(internal("commit Prusa sign-in"))?;
        Ok(url)
    }

    /// Remove the verifier before exchange. Keep the digest until installation
    /// so a cancellation or a newer sign-in wins, even during a provider call.
    pub async fn claim(&self, state: String) -> ApiResult<Claimed> {
        let hash = Sha256::digest(state.as_bytes());
        let sealed = self.claim_verifier(&hash).await?;
        let bytes = self
            .key
            .open_bytes(&self.context("attempt", &hash), &sealed)
            .ok_or(STALE)?;
        let consent: Consent = serde_json::from_slice(&bytes).map_err(|_malformed| STALE)?;
        Ok(Claimed {
            pending: Pending {
                registration: self.app.clone(),
                profile: self.profile,
                state,
                verifier: consent.verifier,
                // SQL enforces the original deadline on both claim and save.
                deadline: tokio::time::Instant::now() + ATTEMPT_LIFETIME,
            },
            destination: consent.destination,
            save: Save {
                hash: hash.into(),
                name: consent.name,
                target: consent.target,
            },
        })
    }

    async fn claim_verifier(&self, hash: &[u8]) -> ApiResult<Vec<u8>> {
        if let Pool::Postgres(pool) = self.pool {
            // Return the pre-update verifier from the locked CTE, not the
            // newly cleared column. One statement makes the claim single-use.
            // ast-grep-ignore: owner-handwritten-query
            return sqlx::query_scalar(
                "with pending as (
                    select profile_id, sealed_attempt from prusa_sign_ins
                    where profile_id = $1 and attempt_hash = $2 and attempt_until > now()
                      and sealed_attempt is not null for update
                 )
                 update prusa_sign_ins a set sealed_attempt = null from pending p
                 where a.profile_id = p.profile_id returning p.sealed_attempt",
            )
            .bind(self.profile)
            .bind(hash)
            .fetch_optional(pool)
            .await
            .map_err(internal("claim Prusa sign-in"))?
            .ok_or(STALE);
        }
        // SQLite reserves the writer before reading the verifier. No other
        // claim, cancellation or attempt can intervene before it is cleared.
        let mut tx = self
            .pool
            .begin()
            .await
            .map_err(internal("start Prusa sign-in claim"))?;
        let scope = attempt_scope(self.profile, hash)
            .and(Expr::col("attempt_until").gt(tx.now()))
            .and(Expr::col("sealed_attempt").is_not_null());
        let pending = Query::select()
            .column("sealed_attempt")
            .from(SIGN_INS)
            .and_where(scope.clone())
            .take();
        let sealed = query_tx!(&mut tx, pending, query_scalar_with, fetch_optional)
            .map_err(internal("read pending Prusa sign-in"))?
            .ok_or(STALE)?;
        let clear = Query::update()
            .table(SIGN_INS)
            .value("sealed_attempt", Expr::null())
            .and_where(scope)
            .take();
        let result = query_tx!(&mut tx, clear, query_with, execute)
            .map_err(internal("claim Prusa sign-in"))?;
        current(result.rows_affected())?;
        tx.commit()
            .await
            .map_err(internal("commit Prusa sign-in claim"))?;
        Ok(sealed)
    }

    pub async fn install(&self, attempt: Save, grant: Grant, subject: [u8; 32]) -> ApiResult<Uuid> {
        if grant.profile != self.profile {
            return Err(STALE);
        }
        let id = attempt.target.map_or_else(Uuid::new_v4, |t| t.id);
        let revision = Uuid::new_v4();
        let context = self.grant_context(id, revision, &subject);
        let sealed = self.seal(&context, grant.tokens)?;
        let mut tx = self.write().await?;
        // Lock the connection before the attempt, as in begin and disconnect.
        if let Some(action) = attempt.target {
            self.prepare_replacement(&mut tx, action, &subject).await?;
        }
        let statement = Query::delete()
            .from_table(SIGN_INS)
            .and_where(attempt_scope(self.profile, &attempt.hash))
            .and_where(Expr::col("attempt_until").gt(tx.now()))
            .and_where(Expr::col("sealed_attempt").is_null())
            .take();
        let claimed = query_tx!(&mut tx, statement, query_with, execute)
            .map_err(internal("complete Prusa sign-in"))?;
        current(claimed.rows_affected())?;
        if attempt.target.is_some() {
            let same_identity = Expr::col("subject_hash").eq(subject.as_slice());
            let statement = Query::update()
                .table(ACCOUNTS)
                .value("name", attempt.name)
                .value("subject_hash", subject.as_slice())
                .value("revision", revision)
                .value("sealed_grant", sealed)
                .value("checked_at", tx.now())
                .value("check_id", Expr::null())
                .value("check_until", Expr::null())
                .value("verified_check", Expr::null())
                .value(
                    "poll_retry_at",
                    Expr::case(same_identity.clone(), Expr::col("poll_retry_at")),
                )
                .value(
                    "poll_failures",
                    Expr::case(same_identity, Expr::col("poll_failures")).finally(0),
                )
                .and_where(Expr::col("profile_id").eq(self.profile))
                .and_where(Expr::col("id").eq(id))
                .take();
            query_tx!(&mut tx, statement, query_with, execute)
        } else {
            let statement = Query::insert()
                .into_table(ACCOUNTS)
                .columns([
                    "id",
                    "name",
                    "subject_hash",
                    "revision",
                    "sealed_grant",
                    "profile_id",
                ])
                .values_panic([
                    id.into(),
                    attempt.name.into(),
                    subject.as_slice().into(),
                    revision.into(),
                    sealed.into(),
                    self.profile.into(),
                ])
                .take();
            query_tx!(&mut tx, statement, query_with, execute)
        }
        .map_err(save_error)?;
        tx.commit()
            .await
            .map_err(internal("commit Prusa account"))?;
        Ok(id)
    }

    async fn prepare_replacement(
        &self,
        tx: &mut Transaction<'_>,
        action: Action,
        subject: &[u8; 32],
    ) -> ApiResult<()> {
        let mut statement = Query::select()
            .column("id")
            .from(ACCOUNTS)
            .and_where(action.account_scope(self.profile))
            .take();
        lock(&mut statement, tx.engine(), LockType::Update);
        let _matched: Uuid = query_tx!(&mut *tx, statement, query_scalar_with, fetch_optional)
            .map_err(internal("lock Prusa replacement"))?
            .ok_or(STALE)?;

        // A different identity must select and prove its own printers.
        // A failed replacement rolls this deletion back with the grant.
        let replaced = Query::select()
            .column("id")
            .from(ACCOUNTS)
            .and_where(account_binding(ACCOUNTS, BINDINGS))
            .and_where(Expr::col("subject_hash").ne(subject.as_slice()))
            .take();
        let statement = Query::delete()
            .from_table(BINDINGS)
            .and_where(Expr::col("profile_id").eq(self.profile))
            .and_where(Expr::col("account_id").eq(action.id))
            .and_where(Expr::exists(replaced))
            .take();
        query_tx!(tx, statement, query_with, execute)
            .map_err(internal("clear replaced Prusa bindings"))?;
        Ok(())
    }
}

fn save_error(error: sqlx::Error) -> ApiError {
    if error
        .as_database_error()
        .is_some_and(|e| e.is_unique_violation())
    {
        return ApiError::CodedConflict {
            code: "prusa_duplicate",
            reason: "This name or Prusa account is already connected in your profile.",
        };
    }
    ApiError::internal("save Prusa account", "database write failed")
}

fn attempt_scope(profile: Uuid, hash: &[u8]) -> Expr {
    Expr::col("profile_id")
        .eq(profile)
        .and(Expr::col("attempt_hash").eq(hash))
}

pub(in crate::prusa) async fn cancel(pool: &Pool, profile: Uuid, state: &str) -> ApiResult<()> {
    let statement = Query::delete()
        .from_table(SIGN_INS)
        .and_where(attempt_scope(profile, &Sha256::digest(state.as_bytes())))
        .take();
    let result =
        query_pool!(pool, statement, query_with, execute).map_err(internal("cancel Prusa"))?;
    current(result.rows_affected())
}
