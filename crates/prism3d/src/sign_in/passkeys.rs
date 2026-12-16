//! Signing in with a passkey, and making one with a setup or invite code (ADR 0004). Each ceremony
//! is two requests: the first sends the browser its options and seals what the second needs in a
//! short cookie, and the second checks what the browser's passkey signed. These routes are open,
//! because they are how a caller gets a session.

use axum::Json;
use axum::Router;
use axum::extract::State;
use axum::http::HeaderMap;
use axum::http::HeaderValue;
use axum::http::StatusCode;
use axum::http::header;
use axum::response::IntoResponse;
use axum::response::Response;
use axum::routing::post;
use serde::Deserialize;
use serde::Serialize;
use serde_json::json;
use url::Url;
use uuid::Uuid;
use webauthn_rs::Webauthn;
use webauthn_rs::WebauthnBuilder;
use webauthn_rs::prelude::CredentialID;
use webauthn_rs::prelude::DiscoverableAuthentication;
use webauthn_rs::prelude::Passkey;
use webauthn_rs::prelude::PasskeyRegistration;
use webauthn_rs::prelude::PublicKeyCredential;
use webauthn_rs::prelude::RegisterPublicKeyCredential;

use super::cookie::Way;
use super::cookie::open_brief;
use super::cookie::seal_brief;
use super::cookie::way_cookie;
use super::passkey_store;
use super::profiles;
use super::provider::consume_login_state;
use super::session::named_cookie;
use super::session::set_session;
use crate::app::AppState;

const CEREMONY_COOKIE: &str = "prism3d_passkey";
const CEREMONY_PATH: &str = "/login/passkey";

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/login/passkey/options", post(sign_in_options))
        .route("/login/passkey", post(sign_in))
        .route("/login/passkey/join/options", post(join_options))
        .route("/login/passkey/join", post(join))
        .route(
            "/login/passkey/add/options",
            post(super::passkey_codes::add_options),
        )
        .route("/login/passkey/add", post(super::passkey_codes::add))
}

/// The workshop as a passkey's relying party, when browsers offer passkeys at its address: https
/// at a domain name, or `localhost`. None at a bare IP address or plain http elsewhere. At
/// `localhost` any port is the workshop, so a development server in front of it works too.
pub fn relying_party(public_url: &str) -> Option<Webauthn> {
    let origin = Url::parse(public_url).ok()?;
    let host = origin.domain()?;
    if origin.scheme() != "https" && host != "localhost" {
        return None;
    }
    WebauthnBuilder::new(host, &origin)
        .ok()?
        .rp_name("Prism3D")
        .allow_any_port(host == "localhost")
        .build()
        .ok()
}

/// What the second request of a ceremony needs from the first.
#[derive(Serialize, Deserialize)]
pub(super) enum Ceremony {
    SignIn(DiscoverableAuthentication),
    Join {
        code: Uuid,
        name: String,
        profile: Uuid,
        registration: PasskeyRegistration,
    },
    /// A device or recovery code adds a passkey to `profile`, which exists.
    AddPasskey {
        code: Uuid,
        profile: Uuid,
        registration: PasskeyRegistration,
    },
}

/// Asks the browser for any passkey it holds for this workshop.
async fn sign_in_options(State(state): State<AppState>) -> Response {
    let Some(party) = relying_party(&state.public_url) else {
        return refused(StatusCode::NOT_FOUND, "unavailable");
    };
    match party.start_discoverable_authentication() {
        Ok((options, authentication)) => {
            begun(&state, &Ceremony::SignIn(authentication), Json(options))
        }
        Err(error) => failed("passkey sign-in options", &error),
    }
}

/// Signs in as the profile whose passkey signed the challenge.
async fn sign_in(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(credential): Json<PublicKeyCredential>,
) -> Response {
    let Some(party) = relying_party(&state.public_url) else {
        return refused(StatusCode::NOT_FOUND, "unavailable");
    };
    let Some(Ceremony::SignIn(authentication)) = ceremony(&state, &headers).await else {
        return refused(StatusCode::FORBIDDEN, "denied");
    };
    let Ok((profile, credential_id)) = party.identify_discoverable_authentication(&credential)
    else {
        return refused(StatusCode::FORBIDDEN, "denied");
    };
    let stored = match passkey_store::by_credential(&state.pool, credential_id).await {
        Ok(Some(stored)) if stored.profile == profile => stored,
        Ok(_) => return refused(StatusCode::FORBIDDEN, "unknown"),
        Err(error) => return failed("passkey lookup", &error),
    };
    let Ok(result) =
        party.finish_discoverable_authentication_v2(&credential, authentication, &stored.passkey)
    else {
        return refused(StatusCode::FORBIDDEN, "denied");
    };
    let id = stored.id;
    if let Err(error) = passkey_store::used(&state.pool, id, &result).await {
        return failed("passkey use", &error);
    }
    signed_in(&state, Way::Passkey(id), profile)
}

#[derive(Deserialize)]
struct JoinOptionsBody {
    code: String,
    name: String,
}

/// Someone new enters a code and the name they chose. The code is checked now and used up once
/// their passkey is made.
async fn join_options(
    State(state): State<AppState>,
    Json(body): Json<JoinOptionsBody>,
) -> Response {
    let Some(party) = relying_party(&state.public_url) else {
        return refused(StatusCode::NOT_FOUND, "unavailable");
    };
    let Some(name) = profiles::profile_name(&body.name) else {
        return refused(StatusCode::BAD_REQUEST, "name");
    };
    let code = match profiles::good_code(&state.pool, &body.code).await {
        Ok(Some(code)) => code,
        Ok(None) => return refused(StatusCode::CONFLICT, "code"),
        Err(error) => return failed("join code", &error),
    };
    let profile = Uuid::new_v4();
    registering(
        &state,
        &party,
        profile,
        &name.clone(),
        None,
        |registration| Ceremony::Join {
            code,
            name,
            profile,
            registration,
        },
    )
}

/// Starts making a passkey for the profile, excluding the ones it holds, and answers with the
/// options and the sealed ceremony.
pub(super) fn registering(
    state: &AppState,
    party: &Webauthn,
    profile: Uuid,
    name: &str,
    held: Option<Vec<CredentialID>>,
    ceremony: impl FnOnce(PasskeyRegistration) -> Ceremony,
) -> Response {
    match party.start_passkey_registration(profile, name, name, held) {
        Ok((options, registration)) => begun(state, &ceremony(registration), discoverable(options)),
        Err(error) => failed("passkey options", &error),
    }
}

/// The passkey a browser just made, with the name it asked for.
#[derive(Deserialize)]
pub(super) struct MadeBody {
    credential: RegisterPublicKeyCredential,
    label: Option<String>,
}

/// A passkey the browser made in the ceremony this browser began, checked, and its label.
pub(super) struct Made {
    pub ceremony: Ceremony,
    pub passkey: Passkey,
    pub label: String,
}

/// Checks the passkey in `body` against the ceremony this browser began, which it ends. Refused
/// when there was none, it made no passkey, or the passkey does not answer it.
pub(super) async fn made(
    state: &AppState,
    headers: &HeaderMap,
    body: MadeBody,
) -> Result<Made, Response> {
    let denied = || refused(StatusCode::FORBIDDEN, "denied");
    let party = relying_party(&state.public_url)
        .ok_or_else(|| refused(StatusCode::NOT_FOUND, "unavailable"))?;
    let ceremony = ceremony(state, headers).await.ok_or_else(denied)?;
    let (Ceremony::Join { registration, .. } | Ceremony::AddPasskey { registration, .. }) =
        &ceremony
    else {
        return Err(denied());
    };
    let passkey = party
        .finish_passkey_registration(&body.credential, registration)
        .map_err(|_| denied())?;
    let label = body
        .label
        .as_deref()
        .and_then(profiles::profile_name)
        .unwrap_or_else(|| "Passkey".to_string());
    Ok(Made {
        ceremony,
        passkey,
        label,
    })
}

/// Signs in with the passkey just saved on `profile`, or says why it was not: its code went
/// first, or saving failed.
pub(super) fn saved(
    state: &AppState,
    saved: Result<Option<Uuid>, sqlx::Error>,
    profile: Uuid,
    what: &'static str,
) -> Response {
    match saved {
        Ok(Some(id)) => signed_in(state, Way::Passkey(id), profile),
        Ok(None) => refused(StatusCode::CONFLICT, "code"),
        Err(error) => failed(what, &error),
    }
}

/// Makes the profile with the passkey the browser just made, using up the code.
async fn join(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<MadeBody>,
) -> Response {
    let made = match made(&state, &headers, body).await {
        Ok(made) => made,
        Err(refusal) => return refusal,
    };
    let Ceremony::Join {
        code,
        name,
        profile,
        ..
    } = made.ceremony
    else {
        return refused(StatusCode::FORBIDDEN, "denied");
    };
    let result = make_profile(&state, code, profile, &name, &made.passkey, &made.label).await;
    saved(&state, result, profile, "passkey join")
}

/// Uses up the code to make the profile with its first passkey. None when the code went first.
async fn make_profile(
    state: &AppState,
    code: Uuid,
    profile: Uuid,
    name: &str,
    passkey: &Passkey,
    label: &str,
) -> Result<Option<Uuid>, sqlx::Error> {
    let mut change = state.pool.begin().await?;
    if !profiles::join(&mut change, code, profile, name).await? {
        return Ok(None);
    }
    let id = passkey_store::add(&mut change, profile, passkey, label).await?;
    change.commit().await?;
    Ok(Some(id))
}

/// Registration options asking for a passkey the browser can find by itself, since sign-in asks
/// for no name.
fn discoverable(options: impl Serialize) -> Json<serde_json::Value> {
    let mut options = json!(options);
    options["publicKey"]["authenticatorSelection"]["residentKey"] = json!("required");
    options["publicKey"]["authenticatorSelection"]["requireResidentKey"] = json!(true);
    Json(options)
}

/// The ceremony this browser began, once: a sealed state is used up when it is opened.
pub(super) async fn ceremony(state: &AppState, headers: &HeaderMap) -> Option<Ceremony> {
    let sealed = named_cookie(headers, CEREMONY_COOKIE)?;
    let ceremony = open_brief(&state.session_key, &sealed)?;
    consume_login_state(&state.pool, &sealed)
        .await
        .unwrap_or(false)
        .then_some(ceremony)
}

/// The options for the browser, with the ceremony sealed in a cookie only these routes receive.
fn begun(state: &AppState, ceremony: &Ceremony, options: impl IntoResponse) -> Response {
    let sealed = seal_brief(&state.session_key, ceremony);
    let cookie = format!(
        "{CEREMONY_COOKIE}={sealed}; HttpOnly; SameSite=Strict; Path={CEREMONY_PATH}; Max-Age=300{}",
        secure(&state.public_url)
    );
    with_cookies(options.into_response(), &[cookie])
}

pub(super) fn signed_in(state: &AppState, way: Way, profile: Uuid) -> Response {
    let session = way_cookie(&state.session_key, way, profile);
    let done = format!(
        "{CEREMONY_COOKIE}=; HttpOnly; SameSite=Strict; Path={CEREMONY_PATH}; Max-Age=0{}",
        secure(&state.public_url)
    );
    with_cookies(
        StatusCode::NO_CONTENT.into_response(),
        &[set_session(&session, &state.public_url), done],
    )
}

fn with_cookies(mut response: Response, cookies: &[String]) -> Response {
    for cookie in cookies {
        if let Ok(value) = HeaderValue::from_str(cookie) {
            response.headers_mut().append(header::SET_COOKIE, value);
        }
    }
    response
}

fn secure(public_url: &str) -> &'static str {
    if public_url.starts_with("https://") {
        "; Secure"
    } else {
        ""
    }
}

/// A refusal the sign-in screen can explain: `error` is one word, such as `code` or `denied`.
pub(super) fn refused(status: StatusCode, error: &'static str) -> Response {
    (status, Json(json!({ "error": error }))).into_response()
}

pub(super) fn failed(what: &'static str, error: &dyn std::fmt::Debug) -> Response {
    tracing::warn!(?error, "{what} failed");
    refused(StatusCode::SERVICE_UNAVAILABLE, "unavailable")
}

#[cfg(test)]
mod tests {
    use axum::http::StatusCode;

    use super::failed;
    use super::relying_party;
    use super::secure;

    #[test]
    fn the_ceremony_cookie_is_secure_only_over_https() {
        assert_eq!(secure("https://workshop.example"), "; Secure");
        assert_eq!(secure("http://localhost:8080"), "");
    }

    #[test]
    fn a_failure_behind_a_ceremony_says_only_that_it_is_unavailable() {
        assert_eq!(
            failed("passkey use", &"database gone").status(),
            StatusCode::SERVICE_UNAVAILABLE
        );
    }

    #[test]
    fn passkeys_need_https_at_a_domain_name_or_localhost() {
        assert!(relying_party("https://workshop.example").is_some());
        assert!(relying_party("https://workshop.example:8443").is_some());
        assert!(relying_party("http://localhost:8080").is_some());
        assert!(relying_party("http://127.0.0.1:8080").is_none());
        assert!(relying_party("https://192.168.1.20").is_none());
        assert!(relying_party("http://workshop.example").is_none());
    }
}
