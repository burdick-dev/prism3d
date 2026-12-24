//! An enrollment is an explicit batch, not a side effect of authorization
//! or discovery. Recheck the selection at confirmation; no browser-supplied
//! status, serial, capability or "passed" flag is trusted.

use std::collections::HashSet;

use axum::extract::{DefaultBodyLimit, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::IntoResponse;
use axum::routing::{get, post};
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::{Value, json};
use uuid::Uuid;

use super::{AppState, Profile, accounts, check};
use crate::error::{ApiError, ApiResult, internal};
use crate::prusa::discovery::printers::{Key, MAX_PRINTERS, Printer, PrinterPage};
use crate::prusa::store::{self, Accounts, Action, STALE, fleet};
use crate::sign_in::permissions::Access;
use printer_service::permissions::Action as Permission;

pub(super) fn routes(base: &str) -> Router<AppState> {
    Router::new()
        .route("/api/printers/prusa-connect", get(list))
        .route("/api/printers/prusa-connect/edit", post(edit))
        .route("/api/printers/prusa-connect/refresh", post(refresh))
        .route("/api/printers/prusa-connect/remove", post(remove))
        .route(&format!("{base}/test-printers"), post(test))
        .route(&format!("{base}/enroll"), post(enroll))
        .layer(DefaultBodyLimit::max(128 * 1024))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Batch<T> {
    id: Uuid,
    revision: Uuid,
    printers: Vec<T>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Draft {
    id: String,
    organization_id: Option<String>,
    proof: String,
    local_id: Option<Uuid>,
    name: String,
    location: Option<String>,
}

impl Draft {
    fn key(&self) -> Key {
        Key {
            id: self.id.clone(),
            organization_id: self.organization_id.clone(),
        }
    }
}

fn normalize(name: &mut String, location: &mut Option<String>) -> ApiResult<()> {
    *name = name.trim().to_owned();
    *location = location
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned);
    if name.is_empty() || name.chars().count() > 256 || name.chars().any(char::is_control) {
        return Err(ApiError::Refused(
            "Choose a printer name of 1 to 256 characters.",
        ));
    }
    if location
        .as_ref()
        .is_some_and(|s| s.chars().count() > 80 || s.chars().any(char::is_control))
    {
        return Err(ApiError::Refused(
            "Choose a location of at most 80 characters.",
        ));
    }
    Ok(())
}

fn validate(keys: &[Key]) -> ApiResult<()> {
    let mut seen = HashSet::new();
    if !(1..=MAX_PRINTERS).contains(&keys.len())
        || keys.iter().any(|k| !k.valid() || !seen.insert(k))
    {
        return Err(ApiError::Refused(
            "Choose distinct printers from this connection.",
        ));
    }
    Ok(())
}

async fn test(
    State(state): State<AppState>,
    Profile(profile): Profile,
    Json(batch): Json<Batch<Key>>,
) -> ApiResult {
    validate(&batch.printers)?;
    let action = Action {
        id: batch.id,
        revision: batch.revision,
    };
    check(&state, profile, action, Some(Request::Test(batch.printers))).await
}

async fn enroll(
    State(state): State<AppState>,
    Profile(profile): Profile,
    Json(mut batch): Json<Batch<Draft>>,
) -> ApiResult {
    let action = Action {
        id: batch.id,
        revision: batch.revision,
    };
    for draft in &mut batch.printers {
        normalize(&mut draft.name, &mut draft.location)?;
    }
    let request = Request::Enroll(batch.printers);
    validate(&request.selection())?;
    check(&state, profile, action, Some(request)).await
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Target {
    pub(super) id: Uuid,
    account_id: Uuid,
    revision: Uuid,
}

impl Target {
    pub(super) fn action(&self) -> Action {
        Action {
            id: self.account_id,
            revision: self.revision,
        }
    }
}

async fn personal_access(state: &AppState, headers: &HeaderMap) -> ApiResult<(Uuid, bool)> {
    match state
        .identity
        .current(headers)
        .await
        .map_err(internal("read Prusa camera permissions"))?
    {
        Some(Access::Admin { profile, .. }) => Ok((profile, true)),
        Some(Access::Member { profile, .. }) => Ok((profile, false)),
        Some(Access::Guest) | None => Err(ApiError::Status(StatusCode::UNAUTHORIZED)),
    }
}

async fn list(State(state): State<AppState>, headers: HeaderMap) -> ApiResult<Json<Value>> {
    let (profile, can_manage_camera) = personal_access(&state, &headers).await?;
    let rows = store::list(&state.pool, profile).await?;
    if rows.is_empty() || !super::enabled(&state).await? {
        return Ok(Json(json!({"printers":[]})));
    }
    let access = accounts(&state, profile, false).await?;
    let revisions: Vec<_> = rows
        .iter()
        .filter(|row| access.connected(row))
        .map(|row| row.revision)
        .collect();
    let printers = fleet::list(&state.pool, profile, &revisions, can_manage_camera).await?;
    Ok(Json(json!({"printers":printers})))
}

/// Resolve the target afresh for every media authorization, including
/// ongoing streams. A camera UUID alone never grants access.
pub(crate) async fn buddy_camera(
    state: &AppState,
    headers: &HeaderMap,
    printer: Uuid,
    camera: Uuid,
) -> ApiResult<url::Url> {
    let (profile, admin) = personal_access(state, headers).await?;
    if !admin {
        return Err(ApiError::Status(StatusCode::FORBIDDEN));
    }
    let access = match accounts(state, profile, false).await {
        Err(ApiError::Unavailable(_)) => return Err(ApiError::Status(StatusCode::NOT_FOUND)),
        result => result?,
    };
    access
        .camera_target(printer, camera)
        .await?
        .ok_or(ApiError::Status(StatusCode::NOT_FOUND))
}

async fn edit(
    State(state): State<AppState>,
    Profile(profile): Profile,
    headers: HeaderMap,
    Json(mut edit): Json<store::Edit>,
) -> ApiResult<StatusCode> {
    normalize(&mut edit.name, &mut edit.location)?;
    let access = accounts(&state, profile, false).await?;
    let _grant = if edit.buddy_camera.is_some() {
        Some(
            state
                .recheck(&headers, Permission::Administer)
                .await
                .map_err(internal("authorize Prusa camera edit"))?
                .ok_or(ApiError::Status(StatusCode::FORBIDDEN))?,
        )
    } else {
        None
    };
    let tx = access.write().await?;
    access.edit_printer(tx, edit).await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn refresh(
    State(state): State<AppState>,
    Profile(profile): Profile,
    Json(target): Json<Target>,
) -> ApiResult {
    let action = target.action();
    let key = fleet::key(&state.pool, profile, action, target.id).await?;
    check(
        &state,
        profile,
        action,
        Some(Request::Refresh(target.id, key)),
    )
    .await
}

async fn remove(
    State(state): State<AppState>,
    Profile(profile): Profile,
    Json(target): Json<Target>,
) -> ApiResult<StatusCode> {
    fleet::remove(&state.pool, profile, target.action(), target.id).await?;
    Ok(StatusCode::NO_CONTENT)
}

pub(super) enum Request<'a> {
    Discover,
    Test(Vec<Key>),
    Enroll(Vec<Draft>),
    Refresh(Uuid, Key),
    Poll(super::poll::Poll<'a>),
}

fn status(printer: Option<&Printer>) -> &'static str {
    match printer {
        Some(p) if p.already_added => "already_added",
        Some(p) if p.tested && p.online == Some(true) => "passed",
        Some(p) if p.tested => "offline",
        _ => "unavailable",
    }
}

async fn save_selection(
    change: &mut fleet::Change<'_>,
    access: &Accounts<'_>,
    action: Action,
    page: &PrinterPage,
    drafts: Vec<Draft>,
) -> ApiResult {
    let mut batch = change.enrollment().await?;
    for draft in drafts {
        let printer = page
            .find(&draft.key())
            .filter(|p| status(Some(p)) == "passed")
            .ok_or(STALE)?;
        access.require_proof(action, printer, &draft.proof)?;
        if draft.local_id != printer.local.as_ref().map(|m| m.id) {
            return Err(STALE);
        }
        batch
            .insert(printer, &draft.name, draft.location.as_deref())
            .await?;
    }
    batch.commit().await?;
    Ok(StatusCode::NO_CONTENT.into_response())
}

fn test_result(
    access: &Accounts<'_>,
    action: Action,
    key: &Key,
    page: &PrinterPage,
) -> ApiResult<Value> {
    let printer = page.find(key);
    let status = status(printer);
    let mut result = json!({"id":key.id, "organization_id":key.organization_id, "status":status});
    if let Some(p) = printer.filter(|_| status == "passed") {
        result["proof"] = json!(access.proof(action, p)?);
        if let Some(local) = &p.local {
            result["local_id"] = json!(local.id);
            result["local_name"] = json!(local.name);
        }
    }
    Ok(result)
}

impl Request<'_> {
    pub(super) fn selection(&self) -> Vec<Key> {
        match self {
            Self::Discover => vec![],
            Self::Test(keys) => keys.clone(),
            Self::Enroll(drafts) => drafts.iter().map(Draft::key).collect(),
            Self::Refresh(_, key) => vec![key.clone()],
            Self::Poll(poll) => poll.batch.keys(),
        }
    }

    pub(super) async fn finish(
        self,
        access: &Accounts<'_>,
        saved: &store::Saved,
        check: Uuid,
        mut page: PrinterPage,
        tx: printer_service::database::Transaction<'_>,
    ) -> ApiResult {
        let action = Action {
            id: saved.id,
            revision: saved.revision,
        };
        let polling = matches!(self, Self::Poll(_));
        let mut change = fleet::Change::begin(access, saved, check, &mut page, tx, polling).await?;
        // Commit loss of access even when enrollment or refresh fails.
        let reply = match self {
            Self::Discover => Ok(Json(&page).into_response()),
            Self::Test(keys) => {
                let results = keys
                    .iter()
                    .map(|key| test_result(access, action, key, &page))
                    .collect::<ApiResult<Vec<_>>>()?;
                Ok(Json(json!({"results":results})).into_response())
            }
            Self::Enroll(drafts) => {
                save_selection(&mut change, access, action, &page, drafts).await
            }
            Self::Poll(poll) => {
                change.poll(poll.batch, &page).await?;
                Ok(StatusCode::NO_CONTENT.into_response())
            }
            Self::Refresh(id, key) => match page.find(&key) {
                Some(p) if p.tested => change
                    .refresh(id, p)
                    .await
                    .map(|()| StatusCode::NO_CONTENT.into_response()),
                Some(_) => Err(super::provider_error(super::Failure::Unavailable)),
                None => Err(STALE),
            },
        };
        change.commit().await?;
        reply
    }
}
