//! The state shared by sign-in routes. The host supplies its own database,
//! deployment key, public origin, configured providers and built web entry.

use std::sync::Arc;

use axum::body::Body;
use axum::http::{StatusCode, header};
use axum::response::Response;
use sqlx::PgPool;

use crate::{Provider, cookie::SessionKey};

#[derive(Clone)]
pub struct AppState {
    pub pool: PgPool,
    pub session_key: Arc<SessionKey>,
    pub public_url: String,
    pub providers: Arc<Vec<Provider>>,
    pub http: reqwest::Client,
    pub web_index: Option<Arc<str>>,
}

pub fn see_other(location: &str, set_cookie: Option<String>) -> Response {
    let mut builder = Response::builder()
        .status(StatusCode::SEE_OTHER)
        .header(header::LOCATION, location);
    if let Some(cookie) = set_cookie {
        builder = builder.header(header::SET_COOKIE, cookie);
    }
    builder.body(Body::empty()).expect("redirect")
}
