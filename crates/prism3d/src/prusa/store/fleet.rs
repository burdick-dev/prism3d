//! Private authorization bindings, not shared printer sessions. Only the
//! selected connection may update its snapshots; no provider call runs in
//! a database transaction.

use std::collections::HashSet;
use std::time::{Duration, SystemTime};

use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use sea_query::{Asterisk, Expr, ExprTrait, Func, JoinType, Order, PostgresQueryBuilder, Query};
use sea_query_sqlx::SqlxBinder;
use serde::Serialize;
use sqlx::types::Json;
use sqlx::types::chrono::{DateTime, Utc};
use sqlx::{AssertSqlSafe, PgPool, Postgres, Transaction};
use uuid::Uuid;

use super::{
    ACCOUNTS, Accounts, Action, BINDINGS, LOCAL_MATCHES, POLL_DUE, STALE, account_binding, camera,
    current, organization_id, postgres,
};
use crate::error::{ApiResult, internal};
use crate::prusa::discovery::printers::{Key, Printer, Telemetry};

mod change;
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
    let account = postgres::POLL_ACCOUNT;
    let local_lost = Expr::col(("l", "seen_at"))
        .gt(Expr::col(("p", "checked_at")))
        .and(Expr::col(("l", "status")).eq("unavailable"));
    let stale = Expr::expr(Func::coalesce([local_lost, Expr::val(false)]))
        .or(Expr::col(("p", "poll_retry_at")).is_not_null())
        .or(Expr::col(("d", "id")).is_not_null());
    let supplement = Expr::expr(Func::coalesce([
        Expr::col(("d", "supplement")),
        Expr::val(false),
    ]));
    let (sql, args) = Query::select()
        .column(("p", Asterisk))
        .column((account, "revision"))
        .expr_as(Expr::col((account, "name")), "connection")
        .expr_as(stale, "stale")
        .expr_as(supplement.and(postgres::poll_ready()), "supplement_due")
        .expr_as(Expr::col(("l", "id")), "local_id")
        .expr_as(Expr::col(("l", "connection_revision")), "local_revision")
        .from_as(BINDINGS, "p")
        .join_as(
            JoinType::InnerJoin,
            ACCOUNTS,
            account,
            account_binding(account, "p"),
        )
        .join_as(
            JoinType::LeftJoin,
            LOCAL_MATCHES,
            "l",
            Expr::col(("l", "prusa_hardware")).equals(("p", "hardware")),
        )
        .join_as(
            JoinType::LeftJoin,
            POLL_DUE,
            "d",
            Expr::col(("d", "id")).equals(("p", "id")),
        )
        .and_where(Expr::col(("p", "profile_id")).eq(profile))
        .and_where(postgres::matches_any(
            Expr::col((account, "revision")),
            revisions.to_vec(),
        ))
        .and_where(Expr::col((account, "sealed_grant")).is_not_null())
        .and_where(Expr::col(("p", "verified_revision")).equals((account, "revision")))
        .order_by(("p", "checked_at"), Order::Desc)
        .order_by(("p", "id"), Order::Asc)
        .build_sqlx(PostgresQueryBuilder);
    let mut rows: Vec<Snapshot> = sqlx::query_as_with(AssertSqlSafe(sql), args)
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
    let (sql, args) = Query::select()
        .column(("p", "provider_id"))
        .expr(organization_id(Expr::col(("p", "organization_id"))))
        .from_as(BINDINGS, "p")
        .join_as(
            JoinType::InnerJoin,
            ACCOUNTS,
            "a",
            account_binding("a", "p"),
        )
        .and_where(Expr::col(("p", "profile_id")).eq(profile))
        .and_where(Expr::col(("p", "account_id")).eq(action.id))
        .and_where(Expr::col(("a", "revision")).eq(action.revision))
        .and_where(Expr::col(("p", "id")).eq(id))
        .build_sqlx(PostgresQueryBuilder);
    let (id, organization_id) = sqlx::query_as_with(AssertSqlSafe(sql), args)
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
    let account = Query::select()
        .column("id")
        .from(ACCOUNTS)
        .and_where(account_binding(ACCOUNTS, BINDINGS))
        .and_where(Expr::col("revision").eq(action.revision))
        .take();
    let (sql, args) = Query::delete()
        .from_table(BINDINGS)
        .and_where(Expr::col("profile_id").eq(profile))
        .and_where(Expr::col("account_id").eq(action.id))
        .and_where(Expr::col("id").eq(id))
        .and_where(Expr::exists(account))
        .build_sqlx(PostgresQueryBuilder);
    let deleted = sqlx::query_with(AssertSqlSafe(sql), args)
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
