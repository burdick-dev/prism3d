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

use super::cookie::Join;
use super::cookie::LoginState;
use super::cookie::login_state;
use super::cookie::open_login_state;
use super::cookie::random_token;
use super::cookie::safe_next;
use super::cookie::session_cookie;
use super::flow;
use super::profiles;
use super::profiles::Admission;
use super::profiles::Arrival;
use super::provider::configured;
use super::provider::consume_login_state;
use super::session::LOGIN_COOKIE;
use super::session::clear_session;
use super::session::current_profile;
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
        .route("/login/join", post(join))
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

/// With one provider and nothing to show, goes straight to that provider. Someone already signed
/// in goes on to `next`. An open workshop still shows the page: it lets everyone in, but the first
/// person sets up there, and anyone may sign in before sign-in is required (ADR 0004).
async fn login(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(query): Query<LoginQuery>,
) -> Response {
    if current_profile(&state, &headers).await.is_some() {
        return see_other(&safe_next(query.next.as_deref()), None);
    }
    let providers = state.providers.as_slice();
    let setup = match profiles::nobody(&state.pool).await {
        Ok(setup) => setup,
        Err(error) => return internal("profiles")(error).into_response(),
    };
    let next = safe_next(query.next.as_deref());
    let passkeys = super::relying_party::relying_party(&state).is_some();
    if let Some(start) = straight_to(providers, &query, setup || passkeys, &next) {
        return see_other(&start, None);
    }
    if let Some(index) = &state.web_index {
        return Html(crate::pages::login_shell(index, &next, state.product)).into_response();
    }
    Html(plain_login(
        providers,
        query.error.as_deref(),
        setup,
        &next,
        state.product,
    ))
    .into_response()
}

/// The only provider's start, when there is nothing to show first: no error, no "stay", and no
/// other choice, such as a setup code to enter or a passkey to sign in with.
fn straight_to(
    providers: &[super::provider::Provider],
    query: &LoginQuery,
    other_choice: bool,
    next: &str,
) -> Option<String> {
    let quiet = query.error.is_none() && query.stay.is_none();
    match providers {
        [only] if quiet && !other_choice => Some(format!(
            "/login/start?provider={}&next={}",
            only.id,
            urlencoding::encode(next)
        )),
        _ => None,
    }
}

/// The page served without the web app. It has no form for a code, so while setup is due it says
/// setup needs the web app and offers no provider, whose sign-in could only be refused.
fn plain_login(
    providers: &[super::provider::Provider],
    error: Option<&str>,
    setup: bool,
    next: &str,
    product: crate::Product,
) -> String {
    if setup {
        return login_page(&[], Some("setup"), next, product);
    }
    let names: Vec<(Uuid, String)> = providers
        .iter()
        .map(|provider| (provider.id, provider.name.clone()))
        .collect();
    login_page(&names, error, next, product)
}

/// The proxy sends a browser here when it opens a page of another frontend, such as the filament
/// app, without a session (`deploy/charts/prism3d/Caddyfile`). The proxy cannot encode an address, so the page's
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
struct SignInChoices {
    /// The workshop's address, `PRISM3D_PUBLIC_URL`. Passkeys and providers work only there, so a
    /// page opened at another, such as `127.0.0.1` for `localhost`, sends the person to it.
    address: String,
    /// True when browsers offer passkeys at the workshop's address.
    passkeys: bool,
    providers: Vec<SignInChoice>,
    /// True while no profile exists: the first person enters the setup code from the log.
    setup: bool,
}

#[derive(Serialize)]
struct SignInChoice {
    id: Uuid,
    name: String,
}

async fn sign_in_choices(State(state): State<AppState>) -> ApiResult<Json<SignInChoices>> {
    let setup = profiles::nobody(&state.pool)
        .await
        .map_err(internal("profiles"))?;
    let providers = state
        .providers
        .iter()
        .map(|provider| SignInChoice {
            id: provider.id,
            name: provider.name.clone(),
        })
        .collect();
    Ok(Json(SignInChoices {
        address: state.public_url.trim_end_matches('/').to_string(),
        passkeys: super::relying_party::relying_party(&state).is_some(),
        providers,
        setup,
    }))
}

#[derive(Deserialize)]
struct StartQuery {
    provider: Uuid,
    next: Option<String>,
}

async fn start(State(state): State<AppState>, Query(query): Query<StartQuery>) -> Response {
    let next = safe_next(query.next.as_deref());
    begin(&state, query.provider, &next, None).await
}

#[derive(Deserialize)]
struct JoinForm {
    code: String,
    name: String,
    provider: Uuid,
    next: Option<String>,
}

/// Someone new enters a code and the name they chose, then signs in with a provider. The code is
/// checked now and used up when the provider answers.
async fn join(State(state): State<AppState>, Form(form): Form<JoinForm>) -> Response {
    let next = safe_next(form.next.as_deref());
    let Some(name) = profiles::profile_name(&form.name) else {
        return see_other(&login_error("name", &next), None);
    };
    let code = match profiles::good_code(&state.pool, &form.code).await {
        Ok(Some(code)) => code,
        Ok(None) => return see_other(&login_error("code", &next), None),
        Err(error) => return internal("join code")(error).into_response(),
    };
    begin(&state, form.provider, &next, Some(Join { code, name })).await
}

/// Sends the browser to the provider with a fresh state, nonce, and PKCE verifier.
async fn begin(state: &AppState, provider_id: Uuid, next: &str, join: Option<Join>) -> Response {
    let next = next.to_string();
    let Some(provider) = configured(&state.providers, provider_id) else {
        return see_other(&login_error("unavailable", &next), None);
    };
    let verifier = random_token();
    let nonce = random_token();
    let bind = random_token();
    let login = LoginState::new(provider.id, &verifier, &nonce, &next, &bind, join);
    let state_value = login_state(&state.session_key, &login);
    let redirect = flow::authorize_redirect(
        &state.http,
        provider,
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

/// Completes a login once: only in the browser that started it, and only while the deployment
/// still lists the provider.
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
    let Some(provider) = configured(&state.providers, login.provider_id) else {
        return denied();
    };
    let redirect_uri = callback_url(&state.public_url);
    let grant = flow::Grant {
        redirect_uri: &redirect_uri,
        code: &code,
        verifier: &login.verifier,
    };
    let Ok(identity) = flow::exchange(&state.http, provider, &grant, &login.nonce).await else {
        return denied();
    };
    let profile = match profile_for(&state, provider, &identity.subject, login.join.as_ref()).await
    {
        Ok(profile) => profile,
        Err(kind) => return see_other(&login_error(kind, &login.next), None),
    };
    let Ok((link, version)) =
        profiles::linked_session(&state.pool, profile, provider.issuer(), &identity.subject).await
    else {
        return denied();
    };
    let cookie = session_cookie(&state.session_key, provider.id, link, profile, version);
    see_other(&login.next, Some(set_session(&cookie, &state.public_url)))
}

/// The profile an identity is linked to, or a new one made with the code it brought. An identity
/// already linked signs in as itself and leaves the code unused.
async fn profile_for(
    state: &AppState,
    provider: &super::provider::Provider,
    subject: &str,
    join: Option<&Join>,
) -> Result<Uuid, &'static str> {
    let arrival = Arrival {
        issuer: provider.issuer(),
        subject,
        provider_name: &provider.name,
        code: join.map(|join| join.code),
        name: join.map_or("", |join| join.name.as_str()),
    };
    match profiles::admit(&state.pool, &arrival).await {
        Ok(Admission::Linked(profile) | Admission::Joined(profile)) => Ok(profile),
        Ok(Admission::Unknown) => Err("unknown"),
        Ok(Admission::CodeGone) => Err("code"),
        Err(error) => {
            tracing::warn!(?error, "sign-in lookup failed");
            Err("unavailable")
        }
    }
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
