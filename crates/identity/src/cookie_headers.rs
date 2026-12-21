//! Reading browser cookies and setting the host's login and session cookies.

use http::{HeaderMap, header};

use crate::cookie::{LOGIN_SECONDS, SESSION_SECONDS};

pub const SESSION_COOKIE: &str = "prism3d_session";
pub const LOGIN_COOKIE: &str = "prism3d_login";
pub const CEREMONY_COOKIE: &str = "prism3d_passkey";

pub fn named_cookie(headers: &HeaderMap, cookie_name: &str) -> Option<String> {
    let mut found = None;
    for value in headers.get_all(header::COOKIE) {
        let Ok(header) = value.to_str() else {
            continue;
        };
        for part in header.split(';') {
            let Some((name, value)) = part.trim().split_once('=') else {
                continue;
            };
            // Neither wire order nor the browser's Path sorting can decide
            // which of two credentials is authoritative.
            if name == cookie_name && found.replace(value).is_some() {
                return None;
            }
        }
    }
    found.map(str::to_owned)
}

pub fn set_login(value: &str, public_url: &str) -> String {
    let same_site = if public_url.starts_with("https://") {
        "; Secure; SameSite=None"
    } else {
        "; SameSite=Lax"
    };
    format!("{LOGIN_COOKIE}={value}; HttpOnly; Path=/; Max-Age={LOGIN_SECONDS}{same_site}")
}

pub fn set_session(value: &str, public_url: &str) -> String {
    format!(
        "{SESSION_COOKIE}={value}; HttpOnly; SameSite=Lax; Path=/; Max-Age={SESSION_SECONDS}{}",
        secure(public_url)
    )
}

pub fn clear_session(public_url: &str) -> String {
    format!(
        "{SESSION_COOKIE}=; HttpOnly; SameSite=Lax; Path=/; Max-Age=0{}",
        secure(public_url)
    )
}

/// Passkey state is scoped to the ceremony endpoints, including when it is cleared.
pub fn ceremony_cookie(value: Option<&str>, public_url: &str) -> String {
    let age = if value.is_some() { LOGIN_SECONDS } else { 0 };
    format!(
        "{CEREMONY_COOKIE}={}; HttpOnly; SameSite=Strict; Path=/login/passkey; Max-Age={age}{}",
        value.unwrap_or_default(),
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
    use super::*;

    #[test]
    fn credentials_must_be_unique_even_across_cookie_headers() {
        for name in [SESSION_COOKIE, LOGIN_COOKIE, CEREMONY_COOKIE] {
            let mut headers = HeaderMap::new();
            headers.insert(
                header::COOKIE,
                format!("{name}=a; {name}=b").parse().unwrap(),
            );
            assert_eq!(named_cookie(&headers, name), None);
            headers.insert(header::COOKIE, format!("{name}=a").parse().unwrap());
            headers.append(header::COOKIE, format!("{name}=a").parse().unwrap());
            assert_eq!(named_cookie(&headers, name), None);
        }
    }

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

    #[test]
    fn cookie_skips_unreadable_headers_and_preserves_equals_in_the_value() {
        let mut headers = HeaderMap::new();
        headers.append(
            header::COOKIE,
            http::HeaderValue::from_bytes(b"\xff").unwrap(),
        );
        headers.append(
            header::COOKIE,
            "other=x; prism3d_login=a=b".parse().unwrap(),
        );
        assert_eq!(named_cookie(&headers, LOGIN_COOKIE).as_deref(), Some("a=b"));
        assert_eq!(named_cookie(&headers, SESSION_COOKIE), None);
    }

    #[test]
    fn passkey_state_is_cleared_on_the_same_path() {
        for (origin, suffix) in [
            ("https://workshop.example", "; Secure"),
            ("http://localhost:8080", ""),
        ] {
            for (value, age) in [(Some("abc"), 300), (None, 0)] {
                assert_eq!(
                    ceremony_cookie(value, origin),
                    format!(
                        "prism3d_passkey={}; HttpOnly; SameSite=Strict; Path=/login/passkey; Max-Age={age}{suffix}",
                        value.unwrap_or_default()
                    )
                );
            }
        }
    }

    #[test]
    fn login_and_session_attributes_match_the_public_origin() {
        let https = "https://workshop.example";
        let http = "http://localhost:8080";
        assert_eq!(
            set_login("abc", https),
            "prism3d_login=abc; HttpOnly; Path=/; Max-Age=300; Secure; SameSite=None"
        );
        assert_eq!(
            set_login("abc", http),
            "prism3d_login=abc; HttpOnly; Path=/; Max-Age=300; SameSite=Lax"
        );
        for (origin, suffix) in [(https, "; Secure"), (http, "")] {
            assert_eq!(
                set_session("abc", origin),
                format!(
                    "prism3d_session=abc; HttpOnly; SameSite=Lax; Path=/; Max-Age=1209600{suffix}"
                )
            );
            assert_eq!(
                clear_session(origin),
                format!("prism3d_session=; HttpOnly; SameSite=Lax; Path=/; Max-Age=0{suffix}")
            );
        }
    }
}
