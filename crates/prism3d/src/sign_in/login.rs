//! Signing in: the login screen, the redirect to a provider, the callback, and signing out.
//! These routes are open, because they are how a caller gets a session.

use axum::Json;
use axum::Router;
use axum::extract::Form;
use axum::extract::Path;
use axum::extract::Query;
use axum::extract::RawQuery;
use axum::extract::State;
use axum::http::HeaderMap;
use axum::response::Html;
use axum::response::IntoResponse;
use axum::response::Response;
use axum::routing::get;
use axum::routing::post;
use serde::Deserialize;
use serde::Serialize;
use uuid::Uuid;

use super::cookie::login_state;
use super::cookie::open_login_state;
use super::cookie::random_token;
use super::cookie::safe_next;
use super::cookie::session_cookie;
use super::flow;
use super::provider::consume_login_state;
use super::provider::enabled_providers;
use super::provider::provider;
use super::session::LOGIN_COOKIE;
use super::session::admitted;
use super::session::clear_session;
use super::session::named_cookie;
use super::session::set_login;
use super::session::set_session;
use crate::app::AppState;
use crate::app::see_other;
use crate::error::ApiResult;
use crate::error::internal;
use crate::pages::login_page;

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/login", get(login))
        .route("/login/return/{*page}", get(return_to))
        .route("/login/start", get(start))
        .route("/login/callback", get(callback_query).post(callback_form))
        .route("/logout", post(logout))
        .route("/api/sign-in", get(sign_in_choices))
}

#[derive(Deserialize)]
struct LoginQuery {
    next: Option<String>,
    error: Option<String>,
    stay: Option<String>,
}

/// With one provider and nothing to show, goes straight to that provider.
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
        Err(error) => return internal("provider list")(error).into_response(),
    };
    let next = safe_next(query.next.as_deref());
    if providers.len() == 1 && query.error.is_none() && query.stay.is_none() {
        let start = format!(
            "/login/start?provider={}&next={}",
            providers[0].id,
            urlencoding::encode(&next)
        );
        return see_other(&start, None);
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

/// The proxy sends a browser here when it opens a page of another frontend, such as the filament
/// app, without a session (`docker/Caddyfile`). The proxy cannot encode an address, so the page's
/// path and query arrive as they were, and leave as one encoded `next`: sign-in then returns the
/// browser to the same page and search.
async fn return_to(Path(page): Path<String>, RawQuery(query): RawQuery) -> Response {
    let mut next = format!("/{page}");
    if let Some(query) = query.filter(|query| !query.is_empty()) {
        next.push('?');
        next.push_str(&query);
    }
    let next = safe_next(Some(&next));
    see_other(&format!("/login?next={}", urlencoding::encode(&next)), None)
}

#[derive(Serialize)]
struct SignInChoice {
    id: Uuid,
    name: String,
}

async fn sign_in_choices(State(state): State<AppState>) -> ApiResult<Json<Vec<SignInChoice>>> {
    let providers = enabled_providers(&state.pool)
        .await
        .map_err(internal("provider list"))?;
    let choices = providers
        .into_iter()
        .map(|provider| SignInChoice {
            id: provider.id,
            name: provider.name,
        })
        .collect();
    Ok(Json(choices))
}

#[derive(Deserialize)]
struct StartQuery {
    provider: Uuid,
    next: Option<String>,
}

/// Sends the browser to the provider with a fresh state, nonce, and PKCE verifier.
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

#[derive(Deserialize)]
struct CallbackParams {
    code: Option<String>,
    state: Option<String>,
}

async fn callback_query(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(params): Query<CallbackParams>,
) -> Response {
    finish(state, &headers, params).await
}

/// A provider with `response_mode=form_post` returns here with a form post.
async fn callback_form(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(params): Form<CallbackParams>,
) -> Response {
    finish(state, &headers, params).await
}

/// Completes a login once: only in the browser that started it, and only while the
/// provider is still enabled.
async fn finish(state: AppState, headers: &HeaderMap, params: CallbackParams) -> Response {
    let (Some(code), Some(state_value)) = (params.code, params.state) else {
        return see_other("/login?error=denied", None);
    };
    let Some(login) = open_login_state(&state.session_key, &state_value) else {
        return see_other("/login?error=denied", None);
    };
    let denied = || see_other(&login_error("denied", &login.next), None);
    if named_cookie(headers, LOGIN_COOKIE).as_deref() != Some(login.bind.as_str()) {
        return denied();
    }
    if !consume_login_state(&state.pool, &state_value)
        .await
        .unwrap_or(false)
    {
        return denied();
    }
    let Some(provider) = provider(&state.pool, login.provider_id)
        .await
        .ok()
        .flatten()
        .filter(|provider| provider.enabled)
    else {
        return denied();
    };
    let redirect_uri = callback_url(&state.public_url);
    let grant = flow::Grant {
        redirect_uri: &redirect_uri,
        code: &code,
        verifier: &login.verifier,
    };
    let Ok(identity) = flow::exchange(&state.http, &provider, &grant, &login.nonce).await else {
        return denied();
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

fn login_error(kind: &str, next: &str) -> String {
    let next = safe_next(Some(next));
    if next == "/" {
        format!("/login?error={kind}")
    } else {
        format!("/login?error={kind}&next={}", urlencoding::encode(&next))
    }
}

fn callback_url(public_url: &str) -> String {
    format!("{}/login/callback", public_url.trim_end_matches('/'))
}
