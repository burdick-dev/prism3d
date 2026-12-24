//! Demand from multiple viewers competes for one short account lease. The
//! database clock, not a browser timer, decides which snapshots need a read.

use printer_service::database::{Read, Transaction, expressions::lock};
use printer_service::{query_pool, query_read, query_tx};
use sea_query::{Expr, ExprTrait, LockType, Order, Query};
use uuid::Uuid;

use super::{Accounts, Action, Change, Key, STALE};
use crate::error::{ApiError, ApiResult, internal};
use crate::prusa::Failure;
use crate::prusa::discovery::printers::{DetailTarget, PrinterPage};
use crate::prusa::store::{ACCOUNTS, BINDINGS, POLL_DUE, Saved, dialect, organization_id};

/// A stale check may be backing off or owned by another viewer.
#[derive(serde::Serialize, sqlx::FromRow)]
pub(super) struct Status {
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    stale: bool,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    supplement_due: bool,
}

#[derive(sqlx::FromRow)]
struct Candidate {
    #[sqlx(flatten)]
    saved: Saved,
    ready: bool,
}

struct Binding {
    id: Uuid,
    key: Key,
    hardware: Option<Vec<u8>>,
}

pub(in crate::prusa) struct Batch(Vec<Binding>);

impl Accounts<'_> {
    pub async fn cancel_poll(&self, action: Action, check: Uuid) -> ApiResult<()> {
        let statement = Query::update()
            .table(ACCOUNTS)
            .value("check_id", Expr::null())
            .value("check_until", Expr::null())
            .and_where(action.account_scope(self.profile))
            .and_where(Expr::col("check_id").eq(check))
            .take();
        query_pool!(self.pool, statement, query_with, execute)
            .map_err(internal("release cancelled Prusa poll"))?;
        Ok(())
    }

    pub async fn poll_due(&self, action: Action, check: Uuid) -> ApiResult<Option<(Saved, Batch)>> {
        let mut tx = self.write().await?;
        let mut statement = Query::select()
            .columns(Saved::COLUMNS)
            .expr_as(dialect::poll_ready(tx.engine(), tx.now()), "ready")
            .from_as(ACCOUNTS, dialect::POLL_ACCOUNT)
            .and_where(action.account_scope(self.profile))
            .take();
        lock(&mut statement, tx.engine(), LockType::Update);
        let candidate: Option<Candidate> =
            query_tx!(&mut tx, statement, query_as_with, fetch_optional)
                .map_err(internal("lock Prusa poll"))?;
        let candidate = candidate
            .filter(|row| self.connected(&row.saved))
            .ok_or(STALE)?;
        if !candidate.ready {
            return Ok(None);
        }
        // Read due times *after* taking the account lock, in a fresh statement
        // snapshot. A concurrent refresh may have committed while we waited.
        // Each provider request can take eight seconds. Leave headroom in
        // the 45-second detail budget and let older bindings go first.
        const MAX_DETAILS_PER_POLL: u64 = 4;
        let statement = Query::select()
            .columns(["id", "provider_id"])
            .expr(organization_id(Expr::col("organization_id")))
            .column("hardware")
            .from(POLL_DUE)
            .and_where(action.binding_scope(self.profile))
            .order_by("checked_at", Order::Asc)
            .order_by("id", Order::Asc)
            .limit(MAX_DETAILS_PER_POLL)
            .take();
        let due: Vec<_> = query_tx!(&mut tx, statement, query_as_with, fetch_all)
            .map_err(internal("select due Prusa bindings"))?;
        if due.is_empty() {
            return Ok(None);
        }
        let saved = self.lease(&mut tx, action, check).await?;
        tx.commit().await.map_err(internal("claim Prusa poll"))?;
        let batch = due
            .into_iter()
            .map(|(id, provider, organization_id, hardware)| Binding {
                id,
                key: Key {
                    id: provider,
                    organization_id,
                },
                hardware,
            })
            .collect();
        Ok(Some((saved, Batch(batch))))
    }

    // An explicit check can also encounter throttling. Never shorten a
    // provider delay when another manual attempt fails during the cooldown.
    pub(in crate::prusa::store) async fn back_off(
        &self,
        tx: &mut Transaction<'_>,
        id: Uuid,
        failure: &Failure,
    ) -> ApiResult<()> {
        // Honor provider throttling for at least ten minutes.
        const MIN_THROTTLE_SECONDS: i64 = 600;
        const MAX_FAILURES: i32 = 4;
        let minimum = match failure {
            Failure::Limited(seconds) => std::cmp::max(*seconds, MIN_THROTTLE_SECONDS),
            _ => 0,
        };
        let engine = tx.engine();
        let statement = Query::update()
            .table(ACCOUNTS)
            .value(
                "poll_retry_at",
                dialect::poll_retry_at(engine, tx.now(), minimum),
            )
            .value("poll_failures", dialect::cap_failures(engine, MAX_FAILURES))
            .and_where(Expr::col("profile_id").eq(self.profile))
            .and_where(Expr::col("id").eq(id))
            .take();
        query_tx!(tx, statement, query_with, execute).map_err(internal("delay Prusa poll"))?;
        Ok(())
    }
}

impl Batch {
    pub fn keys(&self) -> Vec<Key> {
        self.0.iter().map(|b| b.key.clone()).collect()
    }

    /// A current listing can reveal a remap or local match. Removal and
    /// recovery during a slow list must also stop the detail request.
    pub async fn eligible(
        &self,
        account: &Accounts<'_>,
        action: Action,
        (key, hardware): DetailTarget,
    ) -> Result<bool, Failure> {
        let Some(binding) = self.0.iter().find(|b| b.key == key) else {
            return Ok(false);
        };
        binding
            .eligible(account.pool.into(), account.profile, action, hardware)
            .await
            .map_err(|_api_error| Failure::Unavailable)
    }
}

impl Binding {
    async fn eligible(
        &self,
        db: Read<'_, '_>,
        profile: Uuid,
        action: Action,
        hardware: Option<[u8; 32]>,
    ) -> ApiResult<bool> {
        // The view checks health using the saved digest. An unverified
        // binding needs one verified detail to establish its first match;
        // do not suppress that evidence based on listing data alone.
        let due = Query::select()
            .column("id")
            .from(POLL_DUE)
            .and_where(action.binding_scope(profile))
            .and_where(Expr::col("id").eq(self.id))
            .and_where(Expr::col("provider_id").eq(&self.key.id))
            .and_where(
                Expr::col("organization_id").eq(self
                    .key
                    .organization_id
                    .as_deref()
                    .unwrap_or_default()),
            )
            .and_where_option(hardware.map(|digest| {
                Expr::col("hardware")
                    .is_null()
                    .or(Expr::col("hardware").eq(digest.as_slice()))
            }))
            .take();
        let statement = Query::select().expr(Expr::exists(due)).take();
        query_read!(db, statement, query_scalar_with, fetch_one)
            .map_err(internal("recheck due Prusa binding"))
    }
}

impl Change<'_> {
    pub async fn poll(&mut self, batch: Batch, page: &PrinterPage) -> ApiResult<()> {
        let action = Action {
            id: self.account,
            revision: self.revision,
        };
        let mut failed = Vec::new();
        for binding in batch.0 {
            let Some(printer) = page.find(&binding.key).filter(|p| p.tested) else {
                failed.push(binding.id);
                continue;
            };
            if binding.hardware.is_some() && printer.hardware.is_none() {
                failed.push(binding.id);
                continue;
            }
            if !binding
                .eligible(
                    (&mut self.tx).into(),
                    self.profile,
                    action,
                    printer.hardware,
                )
                .await?
            {
                continue;
            }
            match self.refresh(binding.id, printer).await {
                Ok(()) => {}
                Err(ApiError::Conflict(_)) => failed.push(binding.id),
                Err(error) => return Err(error),
            }
        }
        self.finish_poll(action, failed).await
    }

    async fn finish_poll(&mut self, action: Action, failed: Vec<Uuid>) -> ApiResult<()> {
        // Failed details cool down independently of a successful account poll.
        const DETAIL_RETRY_SECONDS: i32 = 300;
        let due = Query::select().column("id").from(POLL_DUE).take();
        let engine = self.tx.engine();
        let statement = Query::update()
            .table(BINDINGS)
            .value(
                "poll_retry_at",
                dialect::after(engine, self.tx.now(), DETAIL_RETRY_SECONDS),
            )
            .and_where(action.binding_scope(self.profile))
            .and_where(dialect::matches_id(engine, Expr::col("id"), failed))
            .and_where(Expr::col("id").in_subquery(due))
            .take();
        query_tx!(&mut self.tx, statement, query_with, execute)
            .map_err(internal("delay failed Prusa details"))?;
        let statement = Query::update()
            .table(ACCOUNTS)
            .value("poll_retry_at", Expr::null())
            .value("poll_failures", 0)
            .and_where(Expr::col("profile_id").eq(self.profile))
            .and_where(Expr::col("id").eq(self.account))
            .take();
        query_tx!(&mut self.tx, statement, query_with, execute)
            .map_err(internal("reset Prusa poll backoff"))?;
        Ok(())
    }
}
