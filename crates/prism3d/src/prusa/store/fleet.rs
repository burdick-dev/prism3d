//! Private authorization bindings, not shared printer sessions. Only the
//! selected connection may update its snapshots; no provider call runs in
//! a database transaction.

use std::collections::HashSet;
use std::time::{Duration, SystemTime};

use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use serde::Serialize;
use sqlx::types::Json;
use sqlx::types::chrono::{DateTime, Utc};
use sqlx::{Acquire, PgPool, Postgres, Transaction};
use uuid::Uuid;

use super::{Accounts, Action, STALE, Saved, camera, current};
use crate::error::{ApiResult, internal};
use crate::prusa::discovery::printers::{Key, LocalMatch, Printer, PrinterPage, Telemetry};

pub(in crate::prusa) mod poll;

// A review may span several independent retries. Bind each pass to its
// own printer, without disclosing a serial or keeping pending drafts.
impl Accounts<'_> {
    fn review_context(&self, action: Action, printer: &Printer) -> ApiResult<Vec<u8>> {
        let local = printer.local.as_ref().map(|m| (m.id, m.revision, &m.name));
        let binding = serde_json::to_vec(&(action, &printer.key, printer.hardware, local))
            .map_err(internal("encode Prusa printer identity"))?;
        Ok(self.context("printer-review", &binding))
    }

    pub fn proof(&self, action: Action, printer: &Printer) -> ApiResult<String> {
        let context = self.review_context(action, printer)?;
        Ok(URL_SAFE_NO_PAD.encode(self.seal(&context, SystemTime::now())?))
    }

    pub fn require_proof(&self, action: Action, printer: &Printer, proof: &str) -> ApiResult<()> {
        let context = self.review_context(action, printer)?;
        let sealed = URL_SAFE_NO_PAD.decode(proof).map_err(|_invalid| STALE)?;
        let bytes = self.key.open_bytes(&context, &sealed).ok_or(STALE)?;
        let issued: SystemTime = serde_json::from_slice(&bytes).map_err(|_malformed| STALE)?;
        if issued.elapsed().map_err(|_issued_in_the_future| STALE)? >= Duration::from_secs(900) {
            return Err(STALE);
        }
        Ok(())
    }
}

#[derive(Serialize, sqlx::FromRow)]
pub(in crate::prusa) struct Snapshot {
    id: Uuid,
    account_id: Uuid,
    revision: Uuid,
    connection: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    local_id: Option<Uuid>,
    #[serde(skip_serializing_if = "Option::is_none")]
    local_revision: Option<Uuid>,
    name: String,
    location: Option<String>,
    model: Option<String>,
    online: Option<bool>,
    state: Option<String>,
    telemetry: Option<Json<Telemetry>>,
    observed_at: Option<DateTime<Utc>>,
    checked_at: DateTime<Utc>,
    #[sqlx(flatten)]
    #[serde(flatten)]
    polling: poll::Status,
    #[sqlx(skip)]
    can_manage_camera: bool,
    cloud_snapshots: bool,
    #[sqlx(skip)]
    can_add_local: bool,
    #[sqlx(skip)]
    #[serde(skip_serializing_if = "Option::is_none")]
    camera: Option<camera::Camera>,
    #[sqlx(flatten)]
    #[serde(skip)]
    stored: camera::Stored,
    #[serde(skip)]
    hardware: Option<Vec<u8>>,
    #[serde(skip)]
    provider_id: String,
    #[serde(skip)]
    organization_id: String,
}

pub(in crate::prusa) async fn list(
    pool: &PgPool,
    profile: Uuid,
    revisions: &[Uuid],
    can_manage_camera: bool,
) -> ApiResult<Vec<Snapshot>> {
    let mut rows = sqlx::query_as::<_, Snapshot>(
        "select p.*, a.revision, a.name as connection,
                (coalesce(l.seen_at > p.checked_at and l.status = 'unavailable', false)
                 or p.poll_retry_at is not null or d.id is not null) as stale,
                (d.supplement is true and prusa_poll_ready(a)) as supplement_due,
                l.id as local_id, l.connection_revision as local_revision from prusa_printers p
         join prusa_accounts a on a.profile_id = p.profile_id and a.id = p.account_id
         left join prusa_local_matches l on l.prusa_hardware = p.hardware
         left join prusa_poll_due d on d.id = p.id
         where p.profile_id = $1 and a.revision = any($2) and a.sealed_grant is not null
         and p.verified_revision = a.revision
         order by p.checked_at desc, p.id",
    )
    .bind(profile)
    .bind(revisions)
    .fetch_all(pool)
    .await
    .map_err(internal("read personal Prusa fleet"))?;
    // Multiple independently authorized connections can see one machine.
    // Present the newest snapshot once, without combining their readings.
    let mut machines = HashSet::new();
    let mut hardware = HashSet::new();
    rows.retain(|row| {
        machines.insert((row.organization_id.clone(), row.provider_id.clone()))
            && row
                .hardware
                .as_ref()
                .is_none_or(|h| hardware.insert(h.clone()))
    });
    if can_manage_camera {
        for row in &mut rows {
            row.can_manage_camera = true;
            row.can_add_local = row.local_id.is_none();
            row.camera = row.stored.shown();
        }
    }
    Ok(rows)
}

pub(in crate::prusa) async fn key(
    pool: &PgPool,
    profile: Uuid,
    action: Action,
    id: Uuid,
) -> ApiResult<Key> {
    let (id, organization_id) = sqlx::query_as(
        "select p.provider_id, nullif(p.organization_id, '') from prusa_printers p
         join prusa_accounts a on p.profile_id = a.profile_id and p.account_id = a.id
         where p.profile_id = $1 and p.account_id = $2 and a.revision = $3 and p.id = $4",
    )
    .bind(profile)
    .bind(action.id)
    .bind(action.revision)
    .bind(id)
    .fetch_optional(pool)
    .await
    .map_err(internal("find personal Prusa printer"))?
    .ok_or(STALE)?;
    Ok(Key {
        id,
        organization_id,
    })
}

pub(in crate::prusa) async fn remove(
    pool: &PgPool,
    profile: Uuid,
    action: Action,
    id: Uuid,
) -> ApiResult<()> {
    let deleted = sqlx::query(
        "delete from prusa_printers p using prusa_accounts a
         where p.profile_id = $1 and p.account_id = $2 and a.revision = $3 and p.id = $4
         and a.profile_id = p.profile_id and a.id = p.account_id",
    )
    .bind(profile)
    .bind(action.id)
    .bind(action.revision)
    .bind(id)
    .execute(pool)
    .await
    .map_err(internal("remove personal Prusa printer"))?;
    current(deleted.rows_affected())
}

pub(in crate::prusa) struct Change<'a> {
    tx: Transaction<'a, Postgres>,
    profile: Uuid,
    account: Uuid,
    revision: Uuid,
    observed_at: DateTime<Utc>,
}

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
        sqlx::query(
            "select id from prusa_accounts where profile_id = $1 and id = $2
                    and revision = $3 and verified_check = $4 and sealed_grant is not null
                    and check_id is null for update",
        )
        .bind(access.profile)
        .bind(saved.id)
        .bind(saved.revision)
        .bind(check)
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

    async fn reconcile(&mut self, page: &mut PrinterPage, polling: bool) -> ApiResult<()> {
        let saved: Vec<(Uuid, String, String, Option<Vec<u8>>)> = sqlx::query_as(
            "select id, organization_id, provider_id, hardware from prusa_printers
             where profile_id = $1 and account_id = $2 and (not $3 or verified_revision = $4)",
        )
        .bind(self.profile)
        .bind(self.account)
        .bind(polling)
        .bind(self.revision)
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
            .filter_map(|p| p.hardware.as_ref().map(|h| h.as_slice()))
            .collect();
        if digests.is_empty() {
            return Ok(());
        }
        let local: Vec<(Vec<u8>, Uuid, Uuid, String)> = sqlx::query_as(
            "select prusa_hardware,id,connection_revision,name from printers
             where protocol = 'prusalink' and address is not null and prusa_hardware = any($1)
             order by id for share",
        )
        .bind(digests)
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
            sqlx::query("update prusa_printers set verified_revision = $4
                where profile_id = $1 and account_id = $2 and id = any($3) and verified_revision <> $4")
                .bind(self.profile).bind(self.account).bind(confirmed).bind(self.revision)
                .execute(&mut *self.tx).await.map_err(internal("confirm Prusa bindings"))?;
        }
        if !removed.is_empty() {
            sqlx::query("delete from prusa_printers where profile_id = $1 and account_id = $2 and id = any($3)")
                .bind(self.profile).bind(self.account).bind(removed)
                .execute(&mut *self.tx).await.map_err(internal("retire inaccessible Prusa printers"))?;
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
        let inserted = sqlx::query(
            "insert into prusa_printers (profile_id, account_id, id, organization_id, provider_id,
             hardware, name, location, model, online, state, verified_revision, telemetry, observed_at)
             values ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13,$14) on conflict do nothing",
        )
        .bind(self.profile)
        .bind(self.account)
        .bind(Uuid::new_v4())
        .bind(printer.key.organization_id.as_deref().unwrap_or_default())
        .bind(&printer.key.id)
        .bind(printer.hardware.as_ref().map(|s| s.as_slice()))
        .bind(name)
        .bind(location)
        .bind(&printer.model)
        .bind(printer.online)
        .bind(&printer.state)
        .bind(self.revision)
        .bind(printer.telemetry.as_ref().map(Json))
        .bind(self.observed_at)
        .execute(&mut *self.tx)
        .await
        .map_err(internal("enroll Prusa printer"))?;
        current(inserted.rows_affected())
    }

    pub async fn refresh(&mut self, id: Uuid, printer: &Printer) -> ApiResult<()> {
        // The account lock serializes writers. Refuse a newly reported
        // serial already in use without aborting the reconciliation.
        let updated = sqlx::query(
            "update prusa_printers set online = $4, state = $5, model = $6, checked_at = now(),
             hardware = coalesce(hardware, $7), telemetry = $8, observed_at = $9, poll_retry_at = null
             where profile_id = $1 and account_id = $2 and id = $3
             and (hardware is null or $7 is null or hardware = $7)
             and not exists (select 1 from prusa_printers other
                 where other.profile_id = $1 and other.account_id = $2
                   and other.id <> $3 and other.hardware = $7)",
        )
        .bind(self.profile)
        .bind(self.account)
        .bind(id)
        .bind(printer.online)
        .bind(&printer.state)
        .bind(&printer.model)
        .bind(printer.hardware.as_ref().map(|s| s.as_slice()))
        .bind(printer.telemetry.as_ref().map(Json))
        .bind(self.observed_at)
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
