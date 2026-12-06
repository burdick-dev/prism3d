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
use super::provider::NewProvider;
use super::provider::all_providers;
use super::provider::consume_login_state;
use super::provider::enabled_providers;
use super::provider::insert_provider;
use super::provider::provider;
use super::provider::save_provider;

const SESSION_COOKIE: &str = "prism3d_session";
const LOGIN_COOKIE: &str = "prism3d_login";
const SESSION_MAX_AGE: u64 = 14 * 24 * 60 * 60;

#[derive(Clone)]
pub struct AppState {
    pub pool: PgPool,
    pub session_key: Arc<Vec<u8>>,
    pub public_url: String,
    pub http: reqwest::Client,
}

pub fn router(state: AppState) -> Router {
    let open = Router::new()
        .route("/", get(home))
        .route("/health", get(health))
        .route("/login", get(login))
        .route("/login/start", get(start))
        .route("/login/callback", get(callback_query).post(callback_form))
        .route("/logout", post(logout));
    let signed_in = Router::new()
        .route(
            "/api/identity-providers",
            get(list_providers).post(create_provider),
        )
        .route("/api/identity-providers/{id}", post(change_provider))
        .route("/api/printers", get(printers))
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
    if !signed_in(&state, request.headers()).await {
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
    if signed_in(&state, &headers).await {
        return see_other(&safe_next(query.next.as_deref()), None);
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
    let names: Vec<(Uuid, String)> = providers
        .into_iter()
        .map(|provider| (provider.id, provider.name))
        .collect();
    Html(login_page(&names, query.error.as_deref(), &next)).into_response()
}

async fn start(State(state): State<AppState>, Query(query): Query<StartQuery>) -> Response {
    let Some(provider) = provider(&state.pool, query.provider).await.ok().flatten() else {
        return see_other("/login?error=unavailable", None);
    };
    if !provider.enabled {
        return see_other("/login?error=unavailable", None);
    }
    let verifier = random_token();
    let nonce = random_token();
    let bind = random_token();
    let next = safe_next(query.next.as_deref());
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
            eprintln!("sign-in failed: {error:?}");
            see_other("/login?error=unavailable", None)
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
        return see_other("/login?error=denied", None);
    }
    if !consume_login(&state, &state_value).await {
        return see_other("/login?error=denied", None);
    }
    let Some(provider) = provider(&state.pool, login.provider_id)
        .await
        .ok()
        .flatten()
    else {
        return see_other("/login?error=denied", None);
    };
    if !provider.enabled {
        return see_other("/login?error=denied", None);
    }
    let identity = flow::exchange(
        &state.http,
        &provider,
        &callback_url(&state.public_url),
        &code,
        &login.verifier,
        &login.nonce,
    )
    .await;
    let Ok(identity) = identity else {
        return see_other("/login?error=denied", None);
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
    if !signed_in(&state, &headers).await {
        return see_other("/login?next=/", None);
    }
    Html(
        r#"<!DOCTYPE html><html lang="en"><head><meta charset="utf-8"><title>Prism3D</title></head><body><main><h1>Prism3D</h1><p>Signed in.</p></main></body></html>"#,
    )
    .into_response()
}

async fn printers(State(state): State<AppState>, headers: HeaderMap) -> StatusCode {
    if signed_in(&state, &headers).await {
        StatusCode::NO_CONTENT
    } else {
        StatusCode::UNAUTHORIZED
    }
}

async fn list_providers(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<Vec<ProviderView>>, StatusCode> {
    if !signed_in(&state, &headers).await {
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
    if !signed_in(&state, &headers).await {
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
    if !signed_in(&state, &headers).await {
        return StatusCode::UNAUTHORIZED;
    }
    let existing = match provider(&state.pool, id).await {
        Ok(Some(provider)) => provider,
        Ok(None) => return StatusCode::NOT_FOUND,
        Err(_) => return StatusCode::INTERNAL_SERVER_ERROR,
    };
    let merged = NewProvider {
        name: body.name.unwrap_or(existing.name),
        protocol: body.protocol.unwrap_or(existing.protocol),
        issuer_url: body.issuer_url.or(existing.issuer_url),
        authorize_url: body.authorize_url.or(existing.authorize_url),
        token_url: body.token_url.or(existing.token_url),
        user_url: body.user_url.or(existing.user_url),
        scope: body.scope.or(existing.scope),
        response_mode: body.response_mode.unwrap_or(existing.response_mode),
        client_id: body.client_id.unwrap_or(existing.client_id),
        client_secret: body.client_secret.unwrap_or(existing.client_secret),
        enabled: body.enabled.unwrap_or(existing.enabled),
    };
    if merged.validate().is_err() {
        return StatusCode::BAD_REQUEST;
    }
    if body.enabled == Some(false) {
        let others: Result<i64, sqlx::Error> = sqlx::query_scalar(
            "select count(*) from identity_providers where enabled and id <> $1",
        )
        .bind(id)
        .fetch_one(&state.pool)
        .await;
        match others {
            Ok(0) => return StatusCode::CONFLICT,
            Ok(_) => {}
            Err(_) => return StatusCode::INTERNAL_SERVER_ERROR,
        }
    }
    match save_provider(&state.pool, id, &merged).await {
        Ok(true) => StatusCode::NO_CONTENT,
        Ok(false) => StatusCode::NOT_FOUND,
        Err(_) => StatusCode::INTERNAL_SERVER_ERROR,
    }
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

#[derive(Deserialize)]
struct ProviderChange {
    name: Option<String>,
    protocol: Option<String>,
    issuer_url: Option<String>,
    authorize_url: Option<String>,
    token_url: Option<String>,
    user_url: Option<String>,
    scope: Option<String>,
    response_mode: Option<String>,
    client_id: Option<String>,
    enabled: Option<bool>,
    client_secret: Option<String>,
}

#[derive(Serialize)]
struct Created {
    id: Uuid,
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
