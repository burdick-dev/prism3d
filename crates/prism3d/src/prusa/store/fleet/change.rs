//! Reconcile a verified provider inventory and write its personal snapshots.

use sea_query::{Expr, ExprTrait, Func, LockType, OnConflict, Order, PostgresQueryBuilder, Query};
use sea_query_sqlx::SqlxBinder;
use sqlx::{Acquire, AssertSqlSafe, Postgres, Transaction};
use uuid::Uuid;

use super::Change;
use crate::error::{ApiResult, internal};
use crate::prusa::discovery::printers::{LocalMatch, Printer, PrinterPage};
use crate::prusa::store::{ACCOUNTS, Accounts, BINDINGS, STALE, Saved, current, postgres};

impl<'a> Change<'a> {
    pub async fn begin(
        access: &'a Accounts<'_>,
        saved: &Saved,
        check: Uuid,
        page: &mut PrinterPage,
        mut tx: Transaction<'a, Postgres>,
        polling: bool,
    ) -> ApiResult<Self> {
        // A newer check, revocation or replacement must win even if it
        // happened between saving a rotated token and applying this read.
        let (sql, args) = Query::select()
            .column("id")
            .from(ACCOUNTS)
            .and_where(saved.action().account_scope(access.profile))
            .and_where(Expr::col("verified_check").eq(check))
            .and_where(Expr::col("sealed_grant").is_not_null())
            .and_where(Expr::col("check_id").is_null())
            .lock(LockType::Update)
            .build_sqlx(PostgresQueryBuilder);
        sqlx::query_with(AssertSqlSafe(sql), args)
            .fetch_optional(&mut *tx)
            .await
            .map_err(internal("lock Prusa binding"))?
            .ok_or(STALE)?;
        let mut change = Self {
            tx,
            profile: access.profile,
            account: saved.id,
            revision: saved.revision,
            observed_at: saved.check_started_at.ok_or(STALE)?,
        };
        change.reconcile(page, polling).await?;
        Ok(change)
    }

    fn scope(&self) -> Expr {
        Expr::col("profile_id")
            .eq(self.profile)
            .and(Expr::col("account_id").eq(self.account))
    }

    async fn reconcile(&mut self, page: &mut PrinterPage, polling: bool) -> ApiResult<()> {
        let (sql, args) = Query::select()
            .columns(["id", "organization_id", "provider_id", "hardware"])
            .from(BINDINGS)
            .and_where(self.scope())
            .and_where_option(polling.then(|| Expr::col("verified_revision").eq(self.revision)))
            .build_sqlx(PostgresQueryBuilder);
        let saved: Vec<(Uuid, String, String, Option<Vec<u8>>)> =
            sqlx::query_as_with(AssertSqlSafe(sql), args)
                .fetch_all(&mut *self.tx)
                .await
                .map_err(internal("read Prusa bindings"))?;
        let mut removed = Vec::new();
        let mut confirmed = Vec::new();
        for (id, org, provider, serial) in saved {
            let item = page.printers.iter_mut().find(|p| {
                p.key.id == provider && p.key.organization_id.as_deref().unwrap_or_default() == org
            });
            match item {
                None if page.complete => removed.push(id),
                Some(p)
                    if serial
                        .as_deref()
                        .zip(p.hardware.as_ref())
                        .is_some_and(|(a, b)| a != b) =>
                {
                    removed.push(id)
                }
                Some(p) => {
                    p.already_added = true;
                    confirmed.push(id);
                }
                None => {}
            }
        }
        self.match_local(page).await?;
        self.apply_inventory(confirmed, removed).await
    }

    // A local match is an offer to link, not a reason to suppress cloud enrollment.
    // Lock only the tested machines until the selection has been committed.
    async fn match_local(&mut self, page: &mut PrinterPage) -> ApiResult<()> {
        let digests: Vec<_> = page
            .printers
            .iter()
            .filter(|p| p.tested && !p.already_added)
            .filter_map(|p| p.hardware.map(|h| h.to_vec()))
            .collect();
        if digests.is_empty() {
            return Ok(());
        }
        let (sql, args) = Query::select()
            .columns(["prusa_hardware", "id", "connection_revision", "name"])
            .from("printers")
            .and_where(Expr::col("protocol").eq("prusalink"))
            .and_where(Expr::col("address").is_not_null())
            .and_where(postgres::matches_any(Expr::col("prusa_hardware"), digests))
            .order_by("id", Order::Asc)
            .lock(LockType::Share)
            .build_sqlx(PostgresQueryBuilder);
        let local: Vec<(Vec<u8>, Uuid, Uuid, String)> =
            sqlx::query_as_with(AssertSqlSafe(sql), args)
                .fetch_all(&mut *self.tx)
                .await
                .map_err(internal("match PrusaLink hardware"))?;
        for printer in page
            .printers
            .iter_mut()
            .filter(|p| p.tested && !p.already_added)
        {
            let Some(digest) = printer.hardware else {
                continue;
            };
            let mut found = local.iter().filter(|(h, ..)| *h == digest);
            let Some((_, id, revision, name)) = found.next() else {
                continue;
            };
            if found.next().is_some() {
                printer.tested = false;
            } else {
                printer.local = Some(LocalMatch {
                    id: *id,
                    revision: *revision,
                    name: name.clone(),
                });
            }
        }
        Ok(())
    }

    async fn apply_inventory(&mut self, confirmed: Vec<Uuid>, removed: Vec<Uuid>) -> ApiResult<()> {
        // Reconsent by the same identity preserves names and locations.
        // Only re-expose bindings present in this grant's own inventory.
        if !confirmed.is_empty() {
            let (sql, args) = Query::update()
                .table(BINDINGS)
                .value("verified_revision", self.revision)
                .and_where(self.scope())
                .and_where(postgres::matches_any(Expr::col("id"), confirmed))
                .and_where(Expr::col("verified_revision").ne(self.revision))
                .build_sqlx(PostgresQueryBuilder);
            sqlx::query_with(AssertSqlSafe(sql), args)
                .execute(&mut *self.tx)
                .await
                .map_err(internal("confirm Prusa bindings"))?;
        }
        if !removed.is_empty() {
            let (sql, args) = Query::delete()
                .from_table(BINDINGS)
                .and_where(self.scope())
                .and_where(postgres::matches_any(Expr::col("id"), removed))
                .build_sqlx(PostgresQueryBuilder);
            sqlx::query_with(AssertSqlSafe(sql), args)
                .execute(&mut *self.tx)
                .await
                .map_err(internal("retire inaccessible Prusa printers"))?;
        }
        Ok(())
    }

    /// A failed batch rolls back its inserts, not the preceding reconciliation.
    pub async fn enrollment(&mut self) -> ApiResult<Change<'_>> {
        Ok(Change {
            tx: self
                .tx
                .begin()
                .await
                .map_err(internal("start Prusa enrollment"))?,
            ..*self
        })
    }

    pub async fn insert(
        &mut self,
        printer: &Printer,
        name: &str,
        location: Option<&str>,
    ) -> ApiResult<()> {
        let telemetry = telemetry_json(printer)?;
        let (sql, args) = Query::insert()
            .into_table(BINDINGS)
            .columns([
                "profile_id",
                "account_id",
                "id",
                "organization_id",
                "provider_id",
                "hardware",
                "name",
                "location",
                "model",
                "online",
                "state",
                "verified_revision",
                "telemetry",
                "observed_at",
            ])
            .values_panic([
                self.profile.into(),
                self.account.into(),
                Uuid::new_v4().into(),
                printer
                    .key
                    .organization_id
                    .as_deref()
                    .unwrap_or_default()
                    .into(),
                (&printer.key.id).into(),
                printer.hardware.map(|h| h.to_vec()).into(),
                name.into(),
                location.into(),
                printer.model.as_deref().into(),
                printer.online.into(),
                printer.state.as_deref().into(),
                self.revision.into(),
                telemetry.into(),
                self.observed_at.into(),
            ])
            .on_conflict(OnConflict::new().do_nothing().to_owned())
            .build_sqlx(PostgresQueryBuilder);
        let inserted = sqlx::query_with(AssertSqlSafe(sql), args)
            .execute(&mut *self.tx)
            .await
            .map_err(internal("enroll Prusa printer"))?;
        current(inserted.rows_affected())
    }

    pub async fn refresh(&mut self, id: Uuid, printer: &Printer) -> ApiResult<()> {
        // The account lock serializes writers. Refuse a newly reported
        // serial already in use without aborting the reconciliation.
        let telemetry = telemetry_json(printer)?;
        let hardware = Expr::val(printer.hardware.map(|h| h.to_vec()));
        let duplicate = Query::select()
            .column("id")
            .from(BINDINGS)
            .and_where(self.scope())
            .and_where(Expr::col("id").ne(id))
            .and_where(Expr::col("hardware").eq(hardware.clone()))
            .take();
        let (sql, args) = Query::update()
            .table(BINDINGS)
            .value("online", printer.online)
            .value("state", printer.state.as_deref())
            .value("model", printer.model.as_deref())
            .value("checked_at", Expr::current_timestamp())
            .value(
                "hardware",
                Func::coalesce([Expr::col("hardware"), hardware.clone()]),
            )
            .value("telemetry", telemetry)
            .value("observed_at", self.observed_at)
            .value("poll_retry_at", Expr::null())
            .and_where(self.scope())
            .and_where(Expr::col("id").eq(id))
            .and_where(
                Expr::col("hardware")
                    .is_null()
                    .or(hardware.clone().is_null())
                    .or(Expr::col("hardware").eq(hardware)),
            )
            .and_where(Expr::not_exists(duplicate))
            .build_sqlx(PostgresQueryBuilder);
        let updated = sqlx::query_with(AssertSqlSafe(sql), args)
            .execute(&mut *self.tx)
            .await
            .map_err(internal("refresh Prusa printer"))?;
        current(updated.rows_affected())
    }

    pub async fn commit(self) -> ApiResult<()> {
        self.tx
            .commit()
            .await
            .map_err(internal("commit Prusa printer check"))
    }
}

fn telemetry_json(printer: &Printer) -> ApiResult<Option<serde_json::Value>> {
    printer
        .telemetry
        .as_ref()
        .map(serde_json::to_value)
        .transpose()
        .map_err(internal("encode Prusa telemetry"))
}
