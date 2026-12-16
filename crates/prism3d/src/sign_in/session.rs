//! Who is calling: the session cookie, and whether the workshop lets them in.

use axum::http::HeaderMap;
use axum::http::StatusCode;
use axum::http::header;

use uuid::Uuid;

use super::cookie::Session;
use super::cookie::Way;
use super::cookie::open_session;
use super::passkey_store::passkey_of;
use super::profiles::profile_exists;
use super::provider::provider;
use crate::app::AppState;

pub const SESSION_COOKIE: &str = "prism3d_session";
pub const LOGIN_COOKIE: &str = "prism3d_login";
const SESSION_MAX_AGE: u64 = 14 * 24 * 60 * 60;

/// True when sign-in is off, or the caller has a session for a profile that still exists, through
/// a way in it still has.
pub async fn admitted(state: &AppState, headers: &HeaderMap) -> Result<bool, StatusCode> {
    let required = super::policy::required(&state.pool)
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    Ok(!required || current_profile(state, headers).await.is_some())
}

/// The caller's profile: its session's, while that profile exists and keeps the way in the session
/// used. Removing a profile, its passkey or its provider ends its sessions.
pub async fn current_profile(state: &AppState, headers: &HeaderMap) -> Option<Uuid> {
    current_session(state, headers)
        .await
        .map(|session| session.profile_id)
}

/// The caller's session, while its profile exists and keeps the way in the session used.
pub async fn current_session(state: &AppState, headers: &HeaderMap) -> Option<Session> {
    let value = named_cookie(headers, SESSION_COOKIE)?;
    let session = open_session(&state.session_key, &value)?;
    let way_in = match session.way {
        Way::Provider(id) => matches!(
            provider(&state.pool, id).await,
            Ok(Some(provider)) if provider.enabled
        ),
        Way::Passkey(id) => passkey_of(&state.pool, id, session.profile_id)
            .await
            .unwrap_or(false),
    };
    let exists = profile_exists(&state.pool, session.profile_id)
        .await
        .unwrap_or(false);
    (way_in && exists).then_some(session)
}

/// The caller's session while sign-in is required. Once it is off, a session left from before
/// stands for no one, since anyone who reaches the workshop is let in alongside it.
pub async fn signed_in_session(state: &AppState, headers: &HeaderMap) -> Option<Session> {
    let required = super::policy::required(&state.pool).await.unwrap_or(false);
    if required {
        current_session(state, headers).await
    } else {
        None
    }
}

pub fn named_cookie(headers: &HeaderMap, cookie_name: &str) -> Option<String> {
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

pub fn set_login(value: &str, public_url: &str) -> String {
    let same_site = if public_url.starts_with("https://") {
        "; Secure; SameSite=None"
    } else {
        "; SameSite=Lax"
    };
    format!("{LOGIN_COOKIE}={value}; HttpOnly; Path=/; Max-Age=300{same_site}")
}

pub fn set_session(value: &str, public_url: &str) -> String {
    format!(
        "{SESSION_COOKIE}={value}; HttpOnly; SameSite=Lax; Path=/; Max-Age={SESSION_MAX_AGE}{}",
        secure(public_url)
    )
}

pub fn clear_session(public_url: &str) -> String {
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

#[cfg(test)]
mod tests {
    use axum::http::HeaderMap;
    use axum::http::header;

    use super::SESSION_COOKIE;
    use super::named_cookie;

    #[test]
    fn cookie_skips_a_part_without_equals() {
        let mut headers = HeaderMap::new();
        headers.insert(
            header::COOKIE,
            "a; prism3d_session=abc".parse().expect("cookie"),
        );
        assert_eq!(
            named_cookie(&headers, SESSION_COOKIE).as_deref(),
            Some("abc")
        );
    }
}
