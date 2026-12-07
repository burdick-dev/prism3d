use std::sync::Arc;

use axum::Json;
use axum::Router;
use axum::body::Body;
use axum::extract::Form;
use axum::extract::Path;
use axum::extract::Query;
use axum::extract::Request;
use axum::extract::State;
use axum::http::HeaderMap;
use axum::http::StatusCode;
use axum::http::header;
use axum::middleware;
use axum::middleware::Next;
use axum::response::Html;
use axum::response::IntoResponse;
use axum::response::Response;
use axum::routing::get;
use axum::routing::post;
use serde::Deserialize;
use serde::Serialize;
use sqlx::PgPool;
use uuid::Uuid;

use super::cookie::login_state;
use super::cookie::open_login_state;
use super::cookie::open_session;
use super::cookie::random_token;
use super::cookie::safe_next;
use super::cookie::session_cookie;
use super::flow;
use super::preset::presets;
use super::provider::NewProvider;
use super::provider::all_providers;
use super::provider::consume_login_state;
use super::provider::enabled_providers;
use super::provider::insert_provider;
use super::provider::provider;
use super::provider::save_provider;
use crate::moonraker;
use crate::printers;
use crate::printers::Sessions;

const SESSION_COOKIE: &str = "prism3d_session";
const LOGIN_COOKIE: &str = "prism3d_login";
const SESSION_MAX_AGE: u64 = 14 * 24 * 60 * 60;

#[derive(Clone)]
pub struct AppState {
    pub pool: PgPool,
    pub session_key: Arc<Vec<u8>>,
    pub public_url: String,
    pub http: reqwest::Client,
    pub sessions: Sessions,
    pub workshop_index: Option<String>,
    pub web_root: std::path::PathBuf,
}

pub fn web_root() -> std::path::PathBuf {
    resolve_web_root(
        std::env::var("PRISM3D_WEB_ROOT").ok().as_deref(),
        &std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../web/dist"),
    )
}

fn resolve_web_root(configured: Option<&str>, compiled: &std::path::Path) -> std::path::PathBuf {
    if let Some(root) = configured.map(str::trim).filter(|root| !root.is_empty()) {
        return std::path::PathBuf::from(root);
    }
    if compiled.join("index.html").is_file() {
        return compiled.to_path_buf();
    }
    std::path::PathBuf::from("web/dist")
}

pub fn router(state: AppState) -> Router {
    let assets = state.web_root.join("assets");
    let open = Router::new()
        .route("/", get(home))
        .route("/health", get(health))
        .route("/login", get(login))
        .route("/login/start", get(start))
        .route("/login/callback", get(callback_query).post(callback_form))
        .route("/logout", post(logout))
        .route("/settings", get(settings))
        .route("/api/sign-in", get(sign_in_choices))
        .nest_service("/assets", tower_http::services::ServeDir::new(assets));
    let signed_in = Router::new()
        .route(
            "/api/identity-providers",
            get(list_providers).post(create_provider),
        )
        .route("/api/identity-presets", get(identity_presets))
        .route("/api/identity-providers/{id}", post(change_provider))
        .route(
            "/api/sign-in-policy",
            get(sign_in_policy).post(change_sign_in_policy),
        )
        .route("/api/printers", get(printers).post(connect_printer))
        .route("/api/printer-models", get(printer_models))
        .route(
            "/api/printers/{id}",
            post(edit_printer).delete(remove_printer),
        )
        .route_layer(middleware::from_fn_with_state(
            state.clone(),
            require_session,
        ));
    open.merge(signed_in).with_state(state)
}

async fn require_session(
    State(state): State<AppState>,
    request: Request,
    next: Next,
) -> Result<Response, StatusCode> {
    if !admitted(&state, request.headers()).await? {
        return Err(StatusCode::UNAUTHORIZED);
    }
    Ok(next.run(request).await)
}

async fn health() -> &'static str {
    "ok"
}

async fn login(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(query): Query<LoginQuery>,
) -> Response {
    match admitted(&state, &headers).await {
        Ok(true) => return see_other(&safe_next(query.next.as_deref()), None),
        Ok(false) => {}
        Err(status) => return status.into_response(),
    }
    let providers = match enabled_providers(&state.pool).await {
        Ok(providers) => providers,
        Err(_) => return StatusCode::INTERNAL_SERVER_ERROR.into_response(),
    };
    let next = safe_next(query.next.as_deref());
    if providers.len() == 1 && query.error.is_none() && query.stay.is_none() {
        let provider = &providers[0];
        return see_other(
            &format!(
                "/login/start?provider={}&next={}",
                provider.id,
                urlencoding::encode(&next)
            ),
            None,
        );
    }
    if let Some(index) = state.workshop_index.clone() {
        return Html(index).into_response();
    }
    let names: Vec<(Uuid, String)> = providers
        .into_iter()
        .map(|provider| (provider.id, provider.name))
        .collect();
    Html(login_page(&names, query.error.as_deref(), &next)).into_response()
}

async fn sign_in_choices(
    State(state): State<AppState>,
) -> Result<Json<Vec<SignInChoice>>, StatusCode> {
    let providers = enabled_providers(&state.pool)
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    Ok(Json(
        providers
            .into_iter()
            .map(|provider| SignInChoice {
                id: provider.id,
                name: provider.name,
            })
            .collect(),
    ))
}

async fn settings(State(state): State<AppState>, headers: HeaderMap) -> Response {
    match admitted(&state, &headers).await {
        Ok(true) => {}
        Ok(false) => return see_other("/login?next=/settings", None),
        Err(status) => return status.into_response(),
    }
    if let Some(index) = state.workshop_index.clone() {
        return Html(index).into_response();
    }
    Html(settings_page()).into_response()
}

async fn start(State(state): State<AppState>, Query(query): Query<StartQuery>) -> Response {
    let next = safe_next(query.next.as_deref());
    let Some(provider) = provider(&state.pool, query.provider).await.ok().flatten() else {
        return see_other(&login_error("unavailable", &next), None);
    };
    if !provider.enabled {
        return see_other(&login_error("unavailable", &next), None);
    }
    let verifier = random_token();
    let nonce = random_token();
    let bind = random_token();
    let state_value = login_state(
        &state.session_key,
        provider.id,
        &verifier,
        &nonce,
        &next,
        &bind,
    );
    let redirect = flow::authorize_redirect(
        &state.http,
        &provider,
        &callback_url(&state.public_url),
        &state_value,
        &nonce,
        &verifier,
    )
    .await;
    match redirect {
        Ok(location) => see_other(&location, Some(set_login(&bind, &state.public_url))),
        Err(error) => {
            tracing::warn!(?error, "sign-in failed");
            see_other(&login_error("unavailable", &next), None)
        }
    }
}

async fn callback_query(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(params): Query<CallbackParams>,
) -> Response {
    finish(state, &headers, params).await
}

async fn callback_form(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(params): Form<CallbackParams>,
) -> Response {
    finish(state, &headers, params).await
}

async fn finish(state: AppState, headers: &HeaderMap, params: CallbackParams) -> Response {
    let (Some(code), Some(state_value)) = (params.code, params.state) else {
        return see_other("/login?error=denied", None);
    };
    let Some(login) = open_login_state(&state.session_key, &state_value) else {
        return see_other("/login?error=denied", None);
    };
    if login_cookie(headers).as_deref() != Some(login.bind.as_str()) {
        return see_other(&login_error("denied", &login.next), None);
    }
    if !consume_login(&state, &state_value).await {
        return see_other(&login_error("denied", &login.next), None);
    }
    let Some(provider) = provider(&state.pool, login.provider_id)
        .await
        .ok()
        .flatten()
    else {
        return see_other(&login_error("denied", &login.next), None);
    };
    if !provider.enabled {
        return see_other(&login_error("denied", &login.next), None);
    }
    let redirect_uri = callback_url(&state.public_url);
    let grant = flow::Grant {
        redirect_uri: &redirect_uri,
        code: &code,
        verifier: &login.verifier,
    };
    let identity = flow::exchange(&state.http, &provider, &grant, &login.nonce).await;
    let Ok(identity) = identity else {
        return see_other(&login_error("denied", &login.next), None);
    };
    let cookie = session_cookie(
        &state.session_key,
        provider.id,
        &identity.subject,
        &identity.name,
    );
    see_other(&login.next, Some(set_session(&cookie, &state.public_url)))
}

async fn logout(State(state): State<AppState>) -> Response {
    see_other("/login?stay=1", Some(clear_session(&state.public_url)))
}

async fn home(State(state): State<AppState>, headers: HeaderMap) -> Response {
    match admitted(&state, &headers).await {
        Ok(true) => {}
        Ok(false) => return see_other("/login?next=/", None),
        Err(status) => return status.into_response(),
    }
    if let Some(index) = state.workshop_index.clone() {
        return Html(index).into_response();
    }
    let printers = match printers::list(&state.pool).await {
        Ok(printers) => printers,
        Err(error) => return internal("printer list", &error),
    };
    Html(workshop_page(&printers)).into_response()
}

fn login_error(kind: &str, next: &str) -> String {
    let next = safe_next(Some(next));
    if next == "/" {
        format!("/login?error={kind}")
    } else {
        format!("/login?error={kind}&next={}", urlencoding::encode(&next))
    }
}

async fn printers(State(state): State<AppState>) -> Response {
    match printers::list(&state.pool).await {
        Ok(printers) => Json(
            printers
                .into_iter()
                .map(PrinterView::from)
                .collect::<Vec<_>>(),
        )
        .into_response(),
        Err(error) => internal("printer list", &error),
    }
}

/// JSON only. A form post is a "simple" cross-site request a browser sends without asking,
/// so accepting one would let any page on the network add a printer while sign-in is off.
async fn connect_printer(State(state): State<AppState>, Json(body): Json<ConnectBody>) -> Response {
    let Ok(address) = moonraker::normalize_address(&body.address) else {
        return refused("address");
    };
    if body.name.trim().is_empty() {
        return refused("name");
    }
    let model = match body
        .model
        .as_deref()
        .map(str::trim)
        .filter(|id| !id.is_empty())
    {
        None => crate::models::resolve(None),
        Some(id) => match crate::models::find(id) {
            Some(model) => model,
            None => return refused("model"),
        },
    };
    let token = body
        .token
        .as_deref()
        .map(str::trim)
        .filter(|token| !token.is_empty());
    if let Err(error) = moonraker::probe(&state.http, &address, token).await {
        return refused(probe_error(error));
    }
    let id = match printers::insert(&state.pool, body.name.trim(), &address, token, model.id).await
    {
        Ok(id) => id,
        Err(error) => return internal("printer insert", &error),
    };
    state.sessions.watch(
        state.http.clone(),
        state.pool.clone(),
        id,
        address,
        token.map(str::to_string),
    );
    (StatusCode::CREATED, Json(serde_json::json!({ "id": id }))).into_response()
}

fn probe_error(error: moonraker::ProbeError) -> &'static str {
    match error {
        moonraker::ProbeError::NeedsToken => "token",
        moonraker::ProbeError::BadToken => "token_refused",
        moonraker::ProbeError::Unreachable => "unreachable",
    }
}

/// A 500 that leaves a trace in the log.
fn internal(what: &str, error: &dyn std::fmt::Display) -> Response {
    tracing::error!(%error, "{what} failed");
    StatusCode::INTERNAL_SERVER_ERROR.into_response()
}

/// Shown only when the web app has not been built. Adding a printer needs the built app.
fn workshop_page(printers: &[crate::printers::Printer]) -> String {
    let message = "<p>Build the web app (<code>bun run build</code> in <code>web/</code>) to add printers.</p>";
    let cards = if printers.is_empty() {
        "<p>No printers connected.</p>".to_string()
    } else {
        printers
            .iter()
            .map(|printer| {
                let status = printer.status.as_deref().unwrap_or("unknown");
                let job = match (&printer.job_name, &printer.job_state) {
                    (Some(name), Some(state)) if !name.is_empty() => {
                        format!("{name} ({state})")
                    }
                    _ => "No job".to_string(),
                };
                format!(
                    "<article><h2>{}</h2><p>{}</p><p>{}</p></article>",
                    escape(&printer.name),
                    escape(&printer.address),
                    escape(&format!("{status} · {job}"))
                )
            })
            .collect::<Vec<_>>()
            .join("")
    };
    format!(
        r#"<!DOCTYPE html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>Prism3D</title>
<style>
  :root {{ color-scheme: light dark; }}
  body {{ margin: 0; min-height: 100vh; font: 16px/1.45 ui-sans-serif, system-ui, sans-serif;
    background: #f3f0e8; color: #1d1a16; }}
  main {{ width: min(36rem, calc(100% - 2rem)); margin: 2rem auto; }}
  h1 {{ font-size: 1.5rem; margin: 0 0 0.5rem; }}
  form {{ display: grid; gap: 0.5rem; margin: 1rem 0 1.5rem; }}
  input {{ padding: 0.6rem 0.7rem; border-radius: 0.5rem; border: 1px solid #c8c1b4; }}
  button {{ padding: 0.7rem 1rem; border: 0; border-radius: 0.7rem; background: #1d1a16; color: #f7f4ee; }}
  article {{ padding: 0.8rem 0; border-top: 1px solid #ddd6c8; }}
  .error {{ color: #8d2f2a; }}
  @media (prefers-color-scheme: dark) {{
    body {{ background: #161411; color: #f3f0e8; }}
    input {{ background: #221f1b; color: #f3f0e8; border-color: #3a342c; }}
    button {{ background: #f3f0e8; color: #161411; }}
    .error {{ color: #ffb4ab; }}
  }}
</style>
</head>
<body>
<main>
  <h1>Prism3D</h1>
  {message}
  {cards}
</main>
</body>
</html>"#
    )
}

#[derive(Deserialize)]
struct ConnectBody {
    name: String,
    address: String,
    token: Option<String>,
    model: Option<String>,
}

#[derive(Deserialize)]
struct EditBody {
    name: String,
    model: String,
    address: String,
    /// A new key. Empty keeps the saved one.
    token: Option<String>,
    /// Forgets the saved key, unless a new one was entered.
    #[serde(default)]
    forget_token: bool,
}

fn refused(kind: &str) -> Response {
    (
        StatusCode::UNPROCESSABLE_ENTITY,
        Json(serde_json::json!({ "error": kind })),
    )
        .into_response()
}

/// Saves a changed printer. A new address or key is tested first, the same as adding.
async fn edit_printer(
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
    Json(form): Json<EditBody>,
) -> Response {
    let existing = match printers::connection(&state.pool, id).await {
        Ok(Some(existing)) => existing,
        Ok(None) => return StatusCode::NOT_FOUND.into_response(),
        Err(error) => return internal("printer lookup", &error),
    };
    let Ok(address) = moonraker::normalize_address(&form.address) else {
        return refused("address");
    };
    if form.name.trim().is_empty() {
        return refused("name");
    }
    let Some(model) = crate::models::find(form.model.trim()) else {
        return refused("model");
    };
    let entered = form
        .token
        .as_deref()
        .map(str::trim)
        .filter(|token| !token.is_empty());
    let forget = form.forget_token;
    let token = match (entered, forget) {
        (Some(token), _) => Some(token.to_string()),
        (None, true) => None,
        (None, false) => existing.token.clone(),
    };
    let reconnect = address != existing.address || token != existing.token;
    if reconnect && let Err(error) = moonraker::probe(&state.http, &address, token.as_deref()).await
    {
        return refused(probe_error(error));
    }
    match printers::update(
        &state.pool,
        id,
        form.name.trim(),
        model.id,
        &address,
        token.as_deref(),
    )
    .await
    {
        Ok(true) => {}
        // Removed while the printer was being tested.
        Ok(false) => return StatusCode::NOT_FOUND.into_response(),
        Err(error) => return internal("printer update", &error),
    }
    if reconnect {
        state.sessions.stop(id);
        state
            .sessions
            .watch(state.http.clone(), state.pool.clone(), id, address, token);
    }
    StatusCode::NO_CONTENT.into_response()
}

/// The session is stopped only once the row is gone, so a refused delete keeps it running.
async fn remove_printer(State(state): State<AppState>, Path(id): Path<Uuid>) -> Response {
    match printers::remove(&state.pool, id).await {
        Ok(printers::Removed::Yes) => {
            state.sessions.stop(id);
            StatusCode::NO_CONTENT.into_response()
        }
        Ok(printers::Removed::Missing) => {
            state.sessions.stop(id);
            StatusCode::NOT_FOUND.into_response()
        }
        Ok(printers::Removed::HasHistory) => (
            StatusCode::CONFLICT,
            Json(serde_json::json!({ "error": "history" })),
        )
            .into_response(),
        Err(error) => internal("printer removal", &error),
    }
}

async fn printer_models() -> Json<&'static [crate::models::Model]> {
    Json(crate::models::MODELS)
}

#[derive(Serialize)]
struct PrinterView {
    id: Uuid,
    name: String,
    address: String,
    status: Option<String>,
    job_state: Option<String>,
    job_name: Option<String>,
    job_progress: Option<f64>,
    nozzle_temp: Option<f64>,
    bed_temp: Option<f64>,
    model: &'static crate::models::Model,
    toolheads: Vec<crate::moonraker::Toolhead>,
    chamber_temp: Option<f64>,
    print_duration: Option<f64>,
    slots: Option<Vec<crate::moonraker::Slot>>,
    has_token: bool,
}

impl From<crate::printers::Printer> for PrinterView {
    fn from(printer: crate::printers::Printer) -> Self {
        Self {
            id: printer.id,
            name: printer.name,
            address: printer.address,
            status: printer.status,
            job_state: printer.job_state,
            job_name: printer.job_name,
            job_progress: printer.job_progress,
            nozzle_temp: printer.nozzle_temp,
            bed_temp: printer.bed_temp,
            model: crate::models::resolve(printer.model.as_deref()),
            toolheads: printer.toolheads.map(|json| json.0).unwrap_or_default(),
            chamber_temp: printer.chamber_temp,
            print_duration: printer.print_duration,
            slots: printer.slots.map(|json| json.0),
            has_token: printer.has_token,
        }
    }
}

async fn identity_presets(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<Vec<PresetView>>, StatusCode> {
    if !admitted(&state, &headers).await? {
        return Err(StatusCode::UNAUTHORIZED);
    }
    Ok(Json(presets().iter().map(PresetView::from).collect()))
}

async fn list_providers(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<Vec<ProviderView>>, StatusCode> {
    if !admitted(&state, &headers).await? {
        return Err(StatusCode::UNAUTHORIZED);
    }
    let providers = all_providers(&state.pool)
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    Ok(Json(
        providers.into_iter().map(ProviderView::from).collect(),
    ))
}

async fn create_provider(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<ProviderBody>,
) -> Result<(StatusCode, Json<Created>), StatusCode> {
    if !admitted(&state, &headers).await? {
        return Err(StatusCode::UNAUTHORIZED);
    }
    let provider = body.into_new().map_err(|_| StatusCode::BAD_REQUEST)?;
    let id = insert_provider(&state.pool, &provider)
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    Ok((StatusCode::CREATED, Json(Created { id })))
}

async fn change_provider(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<Uuid>,
    Json(body): Json<ProviderChange>,
) -> StatusCode {
    match admitted(&state, &headers).await {
        Ok(true) => {}
        Ok(false) => return StatusCode::UNAUTHORIZED,
        Err(status) => return status,
    }
    let existing = match provider(&state.pool, id).await {
        Ok(Some(provider)) => provider,
        Ok(None) => return StatusCode::NOT_FOUND,
        Err(_) => return StatusCode::INTERNAL_SERVER_ERROR,
    };
    let merged = NewProvider {
        name: body.name.unwrap_or(existing.name),
        protocol: body.protocol.unwrap_or(existing.protocol),
        issuer_url: changed(body.issuer_url, existing.issuer_url),
        authorize_url: changed(body.authorize_url, existing.authorize_url),
        token_url: changed(body.token_url, existing.token_url),
        user_url: changed(body.user_url, existing.user_url),
        scope: changed(body.scope, existing.scope),
        response_mode: body.response_mode.unwrap_or(existing.response_mode),
        client_id: body.client_id.unwrap_or(existing.client_id),
        client_secret: body.client_secret.unwrap_or(existing.client_secret),
        enabled: body.enabled.unwrap_or(existing.enabled),
    };
    if merged.validate().is_err() {
        return StatusCode::BAD_REQUEST;
    }
    let mut tx = match state.pool.begin().await {
        Ok(tx) => tx,
        Err(error) => return status_of(internal("provider change", &error)),
    };
    let required = match super::policy::lock(&mut tx).await {
        Ok(required) => required,
        Err(error) => return status_of(internal("sign-in policy lock", &error)),
    };
    if required && !merged.enabled {
        match super::policy::enabled_providers(&mut tx, Some(id)).await {
            Ok(0) => return StatusCode::CONFLICT,
            Ok(_) => {}
            Err(error) => return status_of(internal("provider count", &error)),
        }
    }
    let saved = match save_provider(&mut *tx, id, &merged).await {
        Ok(true) => StatusCode::NO_CONTENT,
        Ok(false) => return StatusCode::NOT_FOUND,
        Err(error) => return status_of(internal("provider save", &error)),
    };
    match tx.commit().await {
        Ok(()) => saved,
        Err(error) => status_of(internal("provider change", &error)),
    }
}

/// A field sent as `null` clears it; a field left out keeps the saved value.
fn changed(sent: Option<Option<String>>, saved: Option<String>) -> Option<String> {
    match sent {
        Some(value) => value.filter(|value| !value.trim().is_empty()),
        None => saved,
    }
}

fn status_of(response: Response) -> StatusCode {
    response.status()
}

async fn sign_in_policy(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<SignInPolicy>, StatusCode> {
    if !admitted(&state, &headers).await? {
        return Err(StatusCode::UNAUTHORIZED);
    }
    let required = super::policy::required(&state.pool)
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    Ok(Json(SignInPolicy { required }))
}

async fn change_sign_in_policy(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<SignInPolicyChange>,
) -> StatusCode {
    match admitted(&state, &headers).await {
        Ok(true) => {}
        Ok(false) => return StatusCode::UNAUTHORIZED,
        Err(status) => return status,
    }
    let mut tx = match state.pool.begin().await {
        Ok(tx) => tx,
        Err(error) => return status_of(internal("sign-in policy change", &error)),
    };
    if let Err(error) = super::policy::lock(&mut tx).await {
        return status_of(internal("sign-in policy lock", &error));
    }
    if body.required {
        match super::policy::enabled_providers(&mut tx, None).await {
            Ok(0) => return StatusCode::CONFLICT,
            Ok(_) => {}
            Err(error) => return status_of(internal("provider count", &error)),
        }
    }
    if let Err(error) = sqlx::query("update sign_in_policy set required = $1")
        .bind(body.required)
        .execute(&mut *tx)
        .await
    {
        return status_of(internal("sign-in policy change", &error));
    }
    match tx.commit().await {
        Ok(()) => StatusCode::NO_CONTENT,
        Err(error) => status_of(internal("sign-in policy change", &error)),
    }
}

async fn admitted(state: &AppState, headers: &HeaderMap) -> Result<bool, StatusCode> {
    let required = super::policy::required(&state.pool)
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    Ok(!required || signed_in(state, headers).await)
}

async fn signed_in(state: &AppState, headers: &HeaderMap) -> bool {
    let Some(value) = cookie(headers) else {
        return false;
    };
    let Some(session) = open_session(&state.session_key, &value) else {
        return false;
    };
    match provider(&state.pool, session.provider_id).await {
        Ok(Some(provider)) => provider.enabled,
        _ => false,
    }
}

fn cookie(headers: &HeaderMap) -> Option<String> {
    named_cookie(headers, SESSION_COOKIE)
}

fn login_cookie(headers: &HeaderMap) -> Option<String> {
    named_cookie(headers, LOGIN_COOKIE)
}

fn named_cookie(headers: &HeaderMap, cookie_name: &str) -> Option<String> {
    for value in headers.get_all(header::COOKIE) {
        let Ok(header) = value.to_str() else {
            continue;
        };
        for part in header.split(';') {
            let Some((name, value)) = part.trim().split_once('=') else {
                continue;
            };
            if name == cookie_name {
                return Some(value.to_string());
            }
        }
    }
    None
}

async fn consume_login(state: &AppState, value: &str) -> bool {
    consume_login_state(&state.pool, value)
        .await
        .unwrap_or(false)
}

fn see_other(location: &str, set_cookie: Option<String>) -> Response {
    let mut builder = Response::builder()
        .status(StatusCode::SEE_OTHER)
        .header(header::LOCATION, location);
    if let Some(cookie) = set_cookie {
        builder = builder.header(header::SET_COOKIE, cookie);
    }
    builder.body(Body::empty()).expect("redirect")
}

fn set_login(value: &str, public_url: &str) -> String {
    let same_site = if public_url.starts_with("https://") {
        "; Secure; SameSite=None"
    } else {
        "; SameSite=Lax"
    };
    format!("{LOGIN_COOKIE}={value}; HttpOnly; Path=/; Max-Age=300{same_site}")
}

fn set_session(value: &str, public_url: &str) -> String {
    format!(
        "{SESSION_COOKIE}={value}; HttpOnly; SameSite=Lax; Path=/; Max-Age={SESSION_MAX_AGE}{}",
        secure(public_url)
    )
}

fn clear_session(public_url: &str) -> String {
    format!(
        "{SESSION_COOKIE}=; HttpOnly; SameSite=Lax; Path=/; Max-Age=0{}",
        secure(public_url)
    )
}

fn secure(public_url: &str) -> &'static str {
    if public_url.starts_with("https://") {
        "; Secure"
    } else {
        ""
    }
}

fn callback_url(public_url: &str) -> String {
    format!("{}/login/callback", public_url.trim_end_matches('/'))
}

fn settings_page() -> String {
    r#"<!DOCTYPE html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>Settings · Prism3D</title>
</head>
<body>
<main>
<h1>Settings</h1>
<p>Sign-in providers are edited from the workshop screen.</p>
</main>
</body>
</html>"#
        .to_string()
}

fn login_page(providers: &[(Uuid, String)], error: Option<&str>, next: &str) -> String {
    let next = urlencoding::encode(next);
    let message = match error {
        Some("denied") => "<p class=\"error\">The provider did not sign you in.</p>",
        Some("unavailable") => "<p class=\"error\">The provider could not be reached.</p>",
        _ => "",
    };
    let links = if providers.is_empty() {
        "<p>No identity providers are enabled.</p>".to_string()
    } else {
        providers
            .iter()
            .map(|(id, name)| {
                format!(
                    "<a href=\"/login/start?provider={id}&next={next}\">{name}</a>",
                    name = escape(name)
                )
            })
            .collect::<Vec<_>>()
            .join("")
    };
    format!(
        r#"<!DOCTYPE html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>Sign in · Prism3D</title>
<style>
  :root {{ color-scheme: light dark; }}
  body {{ margin: 0; min-height: 100vh; display: grid; place-items: center;
    font: 16px/1.45 ui-sans-serif, system-ui, sans-serif; background: #f3f0e8; color: #1d1a16; }}
  main {{ width: min(24rem, calc(100% - 2rem)); }}
  h1 {{ font-size: 1.5rem; font-weight: 650; margin: 0 0 0.35rem; }}
  .lede {{ margin: 0 0 1.25rem; color: #5e584e; }}
  a {{ display: block; margin: 0.5rem 0; padding: 0.75rem 1rem; border-radius: 0.7rem;
    background: #1d1a16; color: #f7f4ee; text-align: center; text-decoration: none; }}
  .error {{ margin: 0 0 1rem; color: #8d2f2a; }}
  @media (prefers-color-scheme: dark) {{
    body {{ background: #161411; color: #f3f0e8; }}
    .lede {{ color: #b7b0a4; }}
    .error {{ color: #ffb4ab; }}
    a {{ background: #f3f0e8; color: #161411; }}
  }}
</style>
</head>
<body>
<main>
  <h1>Prism3D</h1>
  <p class="lede">Sign in to the workshop.</p>
  {message}
  {links}
</main>
</body>
</html>"#
    )
}

fn escape(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

#[derive(Deserialize)]
struct LoginQuery {
    next: Option<String>,
    error: Option<String>,
    stay: Option<String>,
}

#[derive(Deserialize)]
struct StartQuery {
    provider: Uuid,
    next: Option<String>,
}

#[derive(Deserialize)]
struct CallbackParams {
    code: Option<String>,
    state: Option<String>,
}

#[cfg(test)]
mod tests {
    use super::cookie;
    use axum::http::HeaderMap;
    use axum::http::header;

    #[test]
    fn cookie_skips_a_part_without_equals() {
        let mut headers = HeaderMap::new();
        headers.insert(
            header::COOKIE,
            "a; prism3d_session=abc".parse().expect("cookie"),
        );
        assert_eq!(cookie(&headers).as_deref(), Some("abc"));
    }

    #[test]
    fn web_root_uses_the_configured_directory_before_the_compiled_one() {
        let compiled = std::env::temp_dir().join("prism3d-web-root-test");
        let _ = std::fs::remove_dir_all(&compiled);
        std::fs::create_dir_all(&compiled).expect("temp web root");
        std::fs::write(compiled.join("index.html"), "<div id=\"root\"></div>").expect("index");
        assert_eq!(
            super::resolve_web_root(Some("/app/web/dist"), &compiled),
            std::path::PathBuf::from("/app/web/dist")
        );
        assert_eq!(super::resolve_web_root(Some("  "), &compiled), compiled);
        assert_eq!(
            super::resolve_web_root(None, std::path::Path::new("/missing/web/dist")),
            std::path::PathBuf::from("web/dist")
        );
        let _ = std::fs::remove_dir_all(&compiled);
    }
}

#[derive(Deserialize)]
struct ProviderBody {
    name: String,
    protocol: String,
    issuer_url: Option<String>,
    authorize_url: Option<String>,
    token_url: Option<String>,
    user_url: Option<String>,
    scope: Option<String>,
    response_mode: Option<String>,
    client_id: String,
    client_secret: String,
    enabled: Option<bool>,
}

impl ProviderBody {
    fn into_new(self) -> Result<NewProvider, &'static str> {
        let provider = NewProvider {
            name: self.name,
            protocol: self.protocol,
            issuer_url: self.issuer_url,
            authorize_url: self.authorize_url,
            token_url: self.token_url,
            user_url: self.user_url,
            scope: self.scope,
            response_mode: self.response_mode.unwrap_or_else(|| "query".to_string()),
            client_id: self.client_id,
            client_secret: self.client_secret,
            enabled: self.enabled.unwrap_or(true),
        };
        provider.validate()?;
        Ok(provider)
    }
}

#[derive(Serialize)]
struct SignInPolicy {
    required: bool,
}

#[derive(Deserialize)]
struct SignInPolicyChange {
    required: bool,
}

#[derive(Deserialize)]
struct ProviderChange {
    name: Option<String>,
    protocol: Option<String>,
    #[serde(default, deserialize_with = "present")]
    issuer_url: Option<Option<String>>,
    #[serde(default, deserialize_with = "present")]
    authorize_url: Option<Option<String>>,
    #[serde(default, deserialize_with = "present")]
    token_url: Option<Option<String>>,
    #[serde(default, deserialize_with = "present")]
    user_url: Option<Option<String>>,
    #[serde(default, deserialize_with = "present")]
    scope: Option<Option<String>>,
    response_mode: Option<String>,
    client_id: Option<String>,
    enabled: Option<bool>,
    client_secret: Option<String>,
}

/// Tells a field sent as `null` (`Some(None)`) apart from one left out (`None`).
fn present<'de, D, T>(deserializer: D) -> Result<Option<Option<T>>, D::Error>
where
    D: serde::Deserializer<'de>,
    T: Deserialize<'de>,
{
    Option::<T>::deserialize(deserializer).map(Some)
}

#[derive(Serialize)]
struct Created {
    id: Uuid,
}

#[derive(Serialize)]
struct SignInChoice {
    id: Uuid,
    name: String,
}

#[derive(Serialize)]
struct PresetView {
    name: String,
    protocol: String,
    issuer_url: Option<String>,
    authorize_url: Option<String>,
    token_url: Option<String>,
    user_url: Option<String>,
    scope: Option<String>,
    response_mode: String,
}

impl From<&super::preset::Preset> for PresetView {
    fn from(preset: &super::preset::Preset) -> Self {
        Self {
            name: preset.name.to_string(),
            protocol: preset.protocol.to_string(),
            issuer_url: preset.issuer_url.map(str::to_string),
            authorize_url: preset.authorize_url.map(str::to_string),
            token_url: preset.token_url.map(str::to_string),
            user_url: preset.user_url.map(str::to_string),
            scope: preset.scope.map(str::to_string),
            response_mode: preset.response_mode.to_string(),
        }
    }
}

#[derive(Serialize)]
struct ProviderView {
    id: Uuid,
    name: String,
    protocol: String,
    enabled: bool,
    issuer_url: Option<String>,
    authorize_url: Option<String>,
    token_url: Option<String>,
    user_url: Option<String>,
    scope: Option<String>,
    response_mode: String,
    client_id: String,
}

impl From<super::provider::Provider> for ProviderView {
    fn from(provider: super::provider::Provider) -> Self {
        Self {
            id: provider.id,
            name: provider.name,
            protocol: provider.protocol,
            enabled: provider.enabled,
            issuer_url: provider.issuer_url,
            authorize_url: provider.authorize_url,
            token_url: provider.token_url,
            user_url: provider.user_url,
            scope: provider.scope,
            response_mode: provider.response_mode,
            client_id: provider.client_id,
        }
    }
}
